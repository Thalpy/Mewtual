//! Cross-version probes using an isolated binary built from pinned main.
use bytes::Bytes;
use catcoms_app::{channel_id, Server};
use catcoms_mls::{InviteToken, MlsDevice};
use catcoms_net::{phase0_peer_id, target_peer_in_multiaddr, MeshService};
use catcoms_rt::{
    Clock, MeshTransport, OsCryptoRng, ProtocolId, SystemClock, TransportError,
    CHAT_V2_DEPENDENCY_KIND, CHAT_V2_DISCOVERY_KIND, CHAT_V2_GOVERNING_KIND, CHAT_V2_JOIN_KIND,
};
use std::{path::Path, process::Stdio, time::Duration};
use tokio::{
    io::AsyncReadExt,
    process::{Child, Command},
    time::timeout,
};

const PROBE: &str = "pinned_main_refuses_populated_text_history_and_preserves_files";
const PROOF: &str = "pinned main refused populated Text Chat V2 and preserved its files";

pub(super) async fn check_with_pinned_main(path: &Path) {
    // Only the rollback CI lane supplies the executable from its isolated
    // source-pinned build. The regular bridge case is unchanged.
    let Some(executable) = std::env::var_os("MEWTUAL_TEXT_ROLLBACK_PROBE") else {
        return;
    };
    let mut probe = main_probe(Path::new(&executable), PROBE);
    probe.env("MEWTUAL_TEXT_ROLLBACK_VAULT", path);
    let mut child = probe.spawn().expect("start the pinned main probe");
    require_probe_result(&mut child, PROOF).await;
}

fn main_probe(executable: &Path, exact_case: &str) -> Command {
    assert!(executable.is_absolute() && executable.is_file());
    let mut probe = Command::new(executable);
    probe
        .args(["--exact", exact_case, "--nocapture", "--test-threads=1"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    probe
}

async fn require_probe_result(child: &mut Child, proof: &str) {
    let (mut output, mut errors) = (Vec::new(), Vec::new());
    let (mut stdout, mut stderr) = (child.stdout.take().unwrap(), child.stderr.take().unwrap());
    let result = timeout(Duration::from_secs(60), async {
        tokio::try_join!(
            child.wait(),
            stdout.read_to_end(&mut output),
            stderr.read_to_end(&mut errors),
        )
    })
    .await;
    let Ok(result) = result else {
        // Wait for Windows to release the old process's vault handles
        // before the fixture's temporary directory can unwind.
        child.kill().await.expect("stop and reap the old probe");
        panic!("pinned main probe exceeded its deadline");
    };
    let (status, _, _) = result.expect("read the pinned main probe result");
    let stdout = String::from_utf8_lossy(&output);
    assert!(
        status.success(),
        "pinned main probe failed: {stdout}\n{}",
        String::from_utf8_lossy(&errors)
    );
    assert_eq!(
        stdout.lines().filter(|line| line.contains(proof)).count(),
        1,
        "{stdout}"
    );
    println!("\n{proof}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "requires the isolated pinned-main executable from native-default-rollback CI"]
async fn native_text_reserved_requests_against_pinned_main_preserve_legacy_chat() {
    let executable = std::env::var_os("MEWTUAL_TEXT_ROLLBACK_PROBE").expect("pinned main probe");
    let directory = tempfile::tempdir().unwrap();
    let mut probe = main_probe(
        Path::new(&executable),
        "pinned_main_rejects_text_v2_kinds_and_serves_legacy_chat",
    );
    let mut child = probe
        .env("MEWTUAL_TEXT_COMPAT_DIRECTORY", directory.path())
        .spawn()
        .expect("start pinned legacy TCP App");
    let fixture = directory.path().to_path_buf();
    let mut current = tokio::task::JoinSet::new();
    current.spawn(async move {
        // The invite was signed by the old App and names its real TCP listener.
        wait_for_fixture_file(&fixture.join("invite.raw")).await;
        let invite =
            InviteToken::decode(&std::fs::read(fixture.join("invite.raw")).unwrap()).unwrap();
        assert!(invite.verify_self());
        let address = invite.bootstrap[0].parse().unwrap();
        let peer = phase0_peer_id(&target_peer_in_multiaddr(&address).unwrap());
        let (mesh, _) = MeshService::new_tcp(None, &[]).unwrap();
        let sender = mesh.local_peer();
        mesh.dial(address).await.unwrap();
        mesh.wait_for_peer_connected(peer).await.unwrap();
        let protocol = ProtocolId("/catcoms/rr/1");
        for kind in [
            CHAT_V2_JOIN_KIND,
            CHAT_V2_DEPENDENCY_KIND,
            CHAT_V2_GOVERNING_KIND,
        ] {
            let reply = mesh
                .request_connected(peer, protocol, Bytes::from(vec![kind, 0]))
                .await;
            assert!(
                matches!(reply, Err(TransportError::NoResponse)),
                "kind {kind} was not omitted"
            );
        }
        // Discovery was introduced after the pin. Its older ordinary Sync
        // handler returns an empty reply for the unknown kind and cannot
        // interpret its bytes as a legacy chat or membership operation.
        let discovery = mesh
            .request_connected(
                peer,
                protocol,
                Bytes::from_static(&[CHAT_V2_DISCOVERY_KIND, 0]),
            )
            .await
            .unwrap();
        assert!(discovery.is_empty());
        std::fs::write(fixture.join("text-v2-probes-finished"), []).unwrap();
        wait_for_fixture_file(&fixture.join("legacy-ready")).await;

        let mut current = Server::join(
            mesh,
            MlsDevice::generate().unwrap(),
            OsCryptoRng,
            Box::new(SystemClock),
            "current legacy member",
            peer,
            &invite,
        )
        .await
        .unwrap();
        assert_eq!(current.group_id(), invite.group_id);
        assert_eq!(current.member_count(), 2);
        let general = channel_id("general");
        current.open_channel(general).await.unwrap();
        current
            .send_message(general, "mixed-version legacy chat control")
            .await
            .unwrap();
        let messages = current.messages(general);
        assert_eq!(messages.len(), 1);
        let id = messages[0].id.as_bytes();
        assert!(!id.is_empty());
        let sent = [sender.as_bytes().as_slice(), id].concat();
        let (_current, _events, _task) = catcoms_app::spawn(current);
        std::fs::write(fixture.join("legacy-message.next"), sent).unwrap();
        std::fs::rename(
            fixture.join("legacy-message.next"),
            fixture.join("legacy-message.raw"),
        )
        .unwrap();
        // Keep the real legacy sender available for catch-up while the old
        // process checks its own history and roster. No fixture injects text.
        std::future::pending::<()>().await;
    });
    let stopped = tokio::select! {
        _ = require_probe_result(&mut child, "pinned main rejected Text Chat V2 traffic and received legacy chat") => None,
        stopped = current.join_next() => stopped,
    };
    if let Some(stopped) = stopped {
        child.kill().await.expect("stop and reap the old probe");
        stopped.expect("current legacy TCP task failed");
        panic!("legacy sender must stay live until the probe exits");
    }
}

async fn wait_for_fixture_file(path: &Path) {
    while !path.is_file() {
        SystemClock.sleep(Duration::from_millis(10)).await;
    }
}
