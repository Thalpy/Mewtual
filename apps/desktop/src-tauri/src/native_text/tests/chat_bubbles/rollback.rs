//! Optional cross-version probe after the real holder's vault has closed.
use std::{path::Path, process::Stdio, time::Duration};
use tokio::{io::AsyncReadExt, process::Command, time::timeout};

const PROBE: &str = "pinned_main_refuses_populated_text_history_and_preserves_files";
const PROOF: &str = "pinned main refused populated Text Chat V2 and preserved its files";

pub(super) async fn check_with_pinned_main(path: &Path) {
    // Only the rollback CI lane supplies the executable from its isolated
    // source-pinned build. The regular bridge case is unchanged.
    let Some(executable) = std::env::var_os("MEWTUAL_TEXT_ROLLBACK_PROBE") else {
        return;
    };
    let executable = Path::new(&executable);
    assert!(executable.is_absolute() && executable.is_file());
    let mut child = Command::new(executable)
        .env("MEWTUAL_TEXT_ROLLBACK_VAULT", path)
        .args(["--exact", PROBE, "--nocapture", "--test-threads=1"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .expect("start the pinned main probe");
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
        stdout.lines().filter(|line| line.contains(PROOF)).count(),
        1,
        "{stdout}"
    );
    println!("\n{PROOF}");
}
