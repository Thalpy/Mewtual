import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
import { extname, join } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { REVIEWED_TAURI_COMMANDS } from "./tauri-command-security.ts";

const sourceDir = fileURLToPath(new URL(".", import.meta.url));
const nativeDir = fileURLToPath(new URL("../src-tauri/src/", import.meta.url));
const bridgePath = join(nativeDir, "lib.rs");

/**
 * A floor on how many registered commands the extraction must find.
 *
 * This is the assertion the rest of this file was missing, and its absence is why fourteen
 * commands went unreviewed for the whole life of the Studio feature. A regex that matches nothing,
 * or that matches only part of the handler list, produces exactly the same green run as one that
 * matches everything: the ledger below is written from whatever the extractor happened to see, so
 * parity between two views of the same blind spot proves nothing at all. The old pattern could not
 * match a path-qualified registration and quietly reported 154 of 168; nothing noticed.
 *
 * The number is deliberately well under the real count, so it needs no maintenance as commands come
 * and go. Lower it only when the exposed surface has genuinely shrunk, never to get a run green.
 */
const MINIMUM_REGISTERED_COMMANDS = 150;

/**
 * A floor on how many frontend call sites the invoke scan must find, for the same reason.
 *
 * `invoked.length > 0` is not a floor: one surviving call site in one file would satisfy it while
 * every other file had silently stopped being audited.
 */
const MINIMUM_FRONTEND_INVOCATIONS = 120;

/**
 * Every native source that can define a command, keyed by its path below `src-tauri/src`.
 *
 * Commands are not all in `lib.rs`, and every helper here used to read `lib.rs` alone.
 * `creative_blobs.rs`, `studio.rs` and `studio/recovery.rs` define fourteen of them between them,
 * so those fourteen were invisible to this entire file: not classified, not checked for the session
 * gate, not even counted. Walking the tree instead of naming one file is what stops the next module
 * from disappearing the same way.
 */
function nativeSources(): Map<string, string> {
  const sources = new Map<string, string>();
  const walk = (dir: string, prefix: string) => {
    for (const entry of readdirSync(dir, { withFileTypes: true })) {
      const path = join(dir, entry.name);
      if (entry.isDirectory()) walk(path, `${prefix}${entry.name}/`);
      else if (extname(entry.name) === ".rs") sources.set(`${prefix}${entry.name}`, readFileSync(path, "utf8"));
    }
  };
  walk(nativeDir, "");
  assert.ok(sources.has("lib.rs"), "the native bridge source must remain readable from here");
  return sources;
}

/**
 * The IPC names in the `generate_handler!` list.
 *
 * A registration is either a bare function name or a module path, and Tauri derives the IPC name
 * from the function either way: `studio::recovery::studio_recovery_read` is invoked from the
 * webview as `studio_recovery_read`. The module prefix is therefore stripped rather than kept.
 * That holds only while no command configures its attribute, which the test below enforces instead
 * of assuming.
 */
function registeredCommands(source: string): string[] {
  const body = /tauri::generate_handler!\[([\s\S]*?)\]\)/.exec(source)?.[1];
  assert.ok(body, "the Tauri generate_handler list must remain statically enumerable");
  return [...body.matchAll(/^\s*(?:[a-z][a-z0-9_]*::)*([a-z][a-z0-9_]*)\s*,?\s*$/gm)].map((match) => match[1]);
}

/**
 * The privileged read router captures original custody synchronously, before async CommandArg
 * parsing would run. Include its actual canonical command array, while keeping macro function
 * parity independent: inventing dummy command functions would hide a second dispatch path.
 * This is an inventory/drift guard. Native MockRuntime tests exercise real Tauri ACL/dispatch.
 */
function manualCommands(sources: Map<string, string>): string[] {
  const inventory = (path: string, expected: string[]) => {
    const source = sources.get(path);
    assert.ok(source, `manual router must remain readable at ${path}`);
    const body = /^pub\(super\) const COMMANDS: &\[&str\] = &\[([^\]]*)\];/m.exec(source)?.[1];
    assert.ok(body, "manual command names must remain a literal enumerable array");
    const names = [...body.matchAll(/"([a-z][a-z0-9_]*)"/g)].map((match) => match[1]);
    assert.match(body.replace(/"[a-z][a-z0-9_]*"/g, ""), /^[\s,]*$/, "unsupported manual command inventory syntax");
    assert.deepEqual(names, expected, "review any new manual surface explicitly");
    return names;
  };
  const bridge = sources.get("lib.rs") ?? "";
  assert.match(bridge.replace(/\s+/g, ""), /\.invoke_handler\(native_text::with_commands\(admin_chat_ledger::with_commands\(tauri::generate_handler!\[/,
    "the reviewed manual router must wrap the actual normal handler");
  assert.match(sources.get("native_text.rs") ?? "", /if enabled && membership::handles\(invoke\.message\.command\(\)\) \{\s*return membership::route\(invoke, &spawn\);/,
    "the native membership inventory must dispatch through the production router");
  assert.match(sources.get("native_text.rs") ?? "", /if enabled && rejoin::handles\(invoke\.message\.command\(\)\) \{\s*return rejoin::route\(invoke, &spawn\);/,
    "the retired rejoin inventory must dispatch through the production router");
  assert.match(sources.get("native_text.rs") ?? "", /if enabled && invoke\.message\.command\(\) == departure::COMMAND \{\s*return departure::route\(invoke, &spawn\);/,
    "the native Leave inventory must dispatch through the production router");
  assert.match(sources.get("native_text.rs") ?? "", /if enabled && archive::handles\(invoke\.message\.command\(\)\) \{\s*return archive::route\(invoke, &spawn\);/,
    "the departed history inventory must dispatch through the production router");
  return [
    ...inventory("admin_chat_ledger/mod.rs", ["get_admin_chat_ledger", "get_admin_chat_ledger_detail"]),
    ...inventory("native_text/voice.rs", ["native_voice_call"]),
    ...inventory("native_text/membership.rs", ["get_native_chat_members", "remove_native_chat_member", "share_native_chat_contact", "connect_native_chat_contact", "forget_native_chat_contacts", "check_native_chat_removed_posts", "decide_native_chat_held_post", "remember_native_chat_founder_route", "forget_native_chat_founder_route", "get_native_workspace_wiki", "save_native_workspace_wiki", "get_native_workspace_events", "create_native_workspace_event", "delete_native_workspace_event", "get_native_workspace_announcements", "apply_native_workspace_announcement", "get_native_workspace_files", "get_native_workspace_transfers", "read_native_workspace_file", "apply_native_workspace_wiki", "watch_native_studio_pixels", "get_native_server_profile", "set_native_server_profile"]),
    ...inventory("native_text/rejoin.rs", ["rejoin_server"]),
    ...inventory("native_text/departure.rs", ["leave_native_chat_server"]),
    ...inventory("native_text/archive.rs", ["open_departed_chat_archive", "get_departed_chat_history"]),
  ];
}

function allRegisteredCommands(sources = nativeSources()): string[] {
  return [...registeredCommands(sources.get("lib.rs") ?? ""), ...manualCommands(sources)];
}

/**
 * Command functions, wherever they are defined and whatever their visibility.
 *
 * The module commands are `pub(crate)`, which the old `(?:pub\s+)?` could not match. That is the
 * same bug as the handler-list one wearing different clothes: two independent reasons the Studio
 * surface stayed invisible, either of which was enough on its own.
 *
 * Rust comments may separate stacked attributes, and strings/comments may contain convincing
 * command markers. Skip those lexically, then require a supported function prefix rather than
 * searching ahead for an arbitrary `fn`. Unsupported command syntax fails the audit. This only
 * repairs declaration extraction; the later body/gate checks remain a static source heuristic.
 */
function skipRustTrivia(source: string, start: number): number {
  let cursor = start;
  while (cursor < source.length) {
    if (/\s/.test(source[cursor])) cursor += 1;
    else if (source.startsWith("//", cursor)) {
      const end = source.indexOf("\n", cursor + 2);
      cursor = end < 0 ? source.length : end + 1;
    } else if (source.startsWith("/*", cursor)) {
      let depth = 1;
      cursor += 2;
      while (cursor < source.length && depth > 0) {
        if (source.startsWith("/*", cursor)) { depth += 1; cursor += 2; }
        else if (source.startsWith("*/", cursor)) { depth -= 1; cursor += 2; }
        else cursor += 1;
      }
      assert.equal(depth, 0, "unterminated Rust comment in native command audit");
    } else break;
  }
  return cursor;
}

function skipRustLiteral(source: string, start: number): number {
  if (source[start] === '"') {
    let cursor = start + 1;
    while (cursor < source.length) {
      if (source[cursor] === "\\") cursor += 2;
      else if (source[cursor++] === '"') return cursor;
    }
    assert.fail("unterminated Rust string in native command audit");
  }
  if (/[rbc]/.test(source[start] ?? "")) {
    const raw = /^(?:b|c)?r(#{0,255})"/.exec(source.slice(start));
    if (raw) {
      const closing = `"${raw[1]}`;
      const end = source.indexOf(closing, start + raw[0].length);
      assert.ok(end >= 0, "unterminated Rust raw string in native command audit");
      return end + closing.length;
    }
  }
  if (source[start] === "'") {
    // A character is exactly one scalar/escape followed by its closing quote. A lifetime such
    // as 'static has no such close and must not hide the code following it.
    const character = /^'(?:[^'\\]|\\(?:u\{[0-9a-fA-F_]+\}|x[0-9a-fA-F]{2}|.))'/u.exec(source.slice(start));
    if (character) return start + character[0].length;
  }
  return start;
}

function outerAttributeOpening(source: string, start: number): number | undefined {
  if (source[start] !== "#") return undefined;
  const opening = skipRustTrivia(source, start + 1);
  return source[opening] === "[" ? opening : undefined;
}

function isCommandAttribute(source: string, opening: number): boolean {
  let cursor = skipRustTrivia(source, opening + 1);
  if (!/^tauri\b/.test(source.slice(cursor))) return false;
  cursor = skipRustTrivia(source, cursor + "tauri".length);
  if (!source.startsWith("::", cursor)) return false;
  cursor = skipRustTrivia(source, cursor + 2);
  if (!/^command\b/.test(source.slice(cursor))) return false;
  cursor = skipRustTrivia(source, cursor + "command".length);
  assert.equal(source[cursor], "]", "configured or unsupported tauri::command attribute; teach the extractor which IPC name it produces");
  return true;
}

function skipRustAttribute(source: string, opening: number): number {
  let cursor = opening + 1;
  const expectedClosers = ["]"];
  const pairs: Record<string, string> = { "[": "]", "(": ")", "{": "}" };
  while (cursor < source.length) {
    cursor = skipRustTrivia(source, cursor);
    const literalEnd = skipRustLiteral(source, cursor);
    if (literalEnd > cursor) { cursor = literalEnd; continue; }
    const token = source[cursor];
    if (pairs[token]) expectedClosers.push(pairs[token]);
    else if (token !== undefined && "])}".includes(token)) {
      assert.equal(token, expectedClosers.pop(), "mismatched Rust attribute delimiter in native command audit");
      if (expectedClosers.length === 0) return cursor + 1;
    }
    cursor += 1;
  }
  assert.fail("unterminated Rust attribute in native command audit");
}

function commandDefinitions(source: string): { name: string; start: number }[] {
  const definitions: { name: string; start: number }[] = [];
  for (let cursor = 0; cursor < source.length;) {
    cursor = skipRustTrivia(source, cursor);
    const literalEnd = skipRustLiteral(source, cursor);
    if (literalEnd > cursor) { cursor = literalEnd; continue; }
    const opening = outerAttributeOpening(source, cursor);
    if (opening === undefined) { cursor += 1; continue; }
    const start = cursor;
    const command = isCommandAttribute(source, opening);
    cursor = skipRustTrivia(source, skipRustAttribute(source, opening));
    if (!command) continue;
    for (let next = outerAttributeOpening(source, cursor); next !== undefined; next = outerAttributeOpening(source, cursor)) {
      // A command annotation must never disappear into another command's attribute stack.
      assert.ok(!isCommandAttribute(source, next), "duplicate Tauri command attribute");
      cursor = skipRustTrivia(source, skipRustAttribute(source, next));
    }
    const declaration = /^(?:pub(?:\s*\([^)]*\))?\s+)?(?:async\s+)?fn\s+([a-z][a-z0-9_]*)\b/.exec(source.slice(cursor));
    assert.ok(declaration, "every Tauri command attribute must directly precede a supported named function");
    definitions.push({ name: declaration[1], start });
    cursor += declaration[0].length;
  }
  return definitions;
}

function commandFunctions(source: string): string[] {
  return commandDefinitions(source).map(({ name }) => name);
}

/**
 * Where the last command in a file stops.
 *
 * Boundaries here are deliberately generous: a segment runs to the next command attribute and so
 * may contain the helpers written between them. What it must not swallow is a `#[cfg(test)]`
 * module, because test code calls the session-gate helpers freely and would make the last command
 * in a file look gated when it is not.
 */
function endOfCommands(source: string, start: number): number {
  const stops = ["\npub fn run()", "\n#[cfg(test)]"]
    .map((marker) => source.indexOf(marker, start))
    .filter((index) => index > start);
  return stops.length > 0 ? Math.min(...stops) : source.length;
}

function commandSegments(sources: Map<string, string>): Map<string, { file: string; segment: string }> {
  const segments = new Map<string, { file: string; segment: string }>();
  for (const [file, source] of sources) {
    const definitions = commandDefinitions(source);
    for (let index = 0; index < definitions.length; index += 1) {
      const { name, start } = definitions[index];
      const end = definitions[index + 1]?.start ?? endOfCommands(source, start);
      const segment = source.slice(start, end > start ? end : undefined);
      assert.ok(!segments.has(name), `two native sources define a command named ${name}`);
      segments.set(name, { file, segment });
    }
  }
  return segments;
}

/**
 * Extract literal `invoke("name")` calls, tolerating nested TypeScript generic types.
 *
 * `invokeDebugged` counts too. It is the instrumented wrapper, and its callers name their command
 * exactly as a direct caller would; leaving it out would mean every migrated call site silently
 * stopped being audited, which would make the instrumentation a way to bypass this check.
 */
function invokedCommands(source: string): string[] {
  const names: string[] = [];
  const marker = /\binvoke(?:Debugged)?\b/g;
  for (let match = marker.exec(source); match; match = marker.exec(source)) {
    let cursor = marker.lastIndex;
    while (/\s/.test(source[cursor] ?? "")) cursor += 1;
    if (source[cursor] === "<") {
      let depth = 0;
      do {
        if (source[cursor] === "<") depth += 1;
        else if (source[cursor] === ">") depth -= 1;
        cursor += 1;
      } while (cursor < source.length && depth > 0);
      while (/\s/.test(source[cursor] ?? "")) cursor += 1;
    }
    if (source[cursor] !== "(") continue; // an import/reference, not a call
    cursor += 1;
    while (/\s/.test(source[cursor] ?? "")) cursor += 1;
    const quote = source[cursor];
    assert.ok(quote === '"' || quote === "'", "Tauri command names must be static string literals");
    const end = source.indexOf(quote, cursor + 1);
    assert.ok(end > cursor, "unterminated Tauri command literal");
    names.push(source.slice(cursor + 1, end));
  }
  return names;
}

/**
 * The one module allowed to invoke a command it was handed rather than one it names.
 *
 * `diagnostics.ts` is the instrumented-invoke wrapper: it takes a command name from its caller,
 * records the trace around the call, and forwards it. Every *caller* of it still passes a literal,
 * so the guarantee this file exists for is unchanged, and the check below still sees those
 * literals. Widening this list is a security decision: an indirect invoke is a command name that
 * cannot be audited by reading the frontend.
 *
 * `studio-busy.ts` is the Studio session's storage-busy repeat (`busyRetrying`). It wraps a whole
 * `StudioIpc` and forwards each call's own command and arguments unchanged, a bounded number of
 * times. It never picks a command itself. Every Studio call site still names its command as a
 * literal in `studio-native.ts` (`ipc.invoke("studio_apply", …)`), which this scan still reads.
 */
const INVOKE_WRAPPERS = ["diagnostics.ts", "studio-busy.ts"];

test("native command extraction handles stacked attributes and intervening Rust trivia", () => {
  const source = String.raw`
#[allow(dead_code)]
#[tauri::command]
// Preserve a documented exception; fn comment_decoy() is not this command.
#[allow(clippy::too_many_arguments)]
/* outer comment /* nested comment with ] */ still outer */
#[doc = "a closing bracket ] and fn string_decoy() and an escaped quote \""]
#[example(values = [']', '['], text = r##"raw ] #[tauri::command] fn raw_decoy()"##)]
pub(crate) async fn stacked_command() {}
# [ tauri /* path trivia */ :: command ]
/// Documentation after the command attribute.
pub(super) fn plain_command() {}
`;
  assert.deepEqual(commandFunctions(source), ["stacked_command", "plain_command"]);
  const segments = commandSegments(new Map([["fixture.rs", source]]));
  assert.deepEqual([...segments.keys()], ["stacked_command", "plain_command"]);
  assert.ok(!segments.get("stacked_command")!.segment.includes("fn plain_command"));
});

test("comments and literals cannot manufacture native command entries", () => {
  const source = String.raw`
// #[tauri::command] fn line_decoy() {}
/* #[tauri::command] fn block_decoy() {} /* nested */ */
const TEXT: &str = "#[tauri::command] fn string_decoy() {}";
const RAW: &str = r#"#[tauri::command] fn raw_decoy() {}"#;
const BYTE_RAW: &[u8] = br##"#[tauri::command] fn byte_decoy() {}"##;
const C_RAW: &CStr = cr#"#[tauri::command] fn c_decoy() {}"#;
const CHARACTER: char = '\'';
const BYTE_CHARACTER: u8 = b']';
fn helper<'a>(value: &'a str) -> &'a str { value }
#[tauri::command]
async fn actual_command() {}
`;
  assert.deepEqual(commandFunctions(source), ["actual_command"]);
  assert.deepEqual([...commandSegments(new Map([["fixture.rs", source]])).keys()], ["actual_command"]);
});

test("unparsed command declarations fail closed instead of borrowing a later function", () => {
  for (const suffix of [
    "#[allow(dead_code) fn later() {}",
    "#[example(values = [1, 2))] fn mismatched() {}",
    "/* unterminated comment",
    'const OTHER: &str = "not a function"; fn later() {}',
    "struct Other; fn later() {}",
    "#[tauri::command] fn duplicate() {}",
  ]) {
    assert.throws(() => commandFunctions(`#[tauri::command]\n${suffix}`));
    assert.throws(() => commandSegments(new Map([["fixture.rs", `#[tauri::command]\n${suffix}`]])));
  }
  for (const attribute of [
    '#[tauri::command(rename = "other")]',
    '# [ tauri /* path trivia */ :: command (rename = "other") ]',
    "#[tauri::command",
  ]) {
    assert.throws(() => commandFunctions(`${attribute}\nfn later() {}`));
  }
});

function frontendSources(dir: string): string[] {
  const sources: string[] = [];
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const path = join(dir, entry.name);
    if (entry.isDirectory()) sources.push(...frontendSources(path));
    else if (
      [".ts", ".svelte"].includes(extname(entry.name)) &&
      !entry.name.endsWith(".test.ts") &&
      !INVOKE_WRAPPERS.includes(entry.name)
    ) {
      sources.push(readFileSync(path, "utf8"));
    }
  }
  return sources;
}

test("every native command is registered exactly once and classified for security review", () => {
  const sources = nativeSources();
  const generated = registeredCommands(sources.get("lib.rs") ?? "");
  const registered = allRegisteredCommands(sources);
  const functions = [...sources.values()].flatMap(commandFunctions);
  // The IPC name is the function name, which is what makes stripping the module path the right
  // answer above. A configured attribute (`#[tauri::command(rename = "...")]`, or an async-runtime
  // choice) would break that quietly and put a name in this ledger the webview never calls, so it
  // is refused here until whoever adds one teaches the extractor what the IPC name became.
  for (const [file, source] of sources) {
    assert.doesNotMatch(
      source,
      /#\[tauri::command\s*\(/,
      `${file} configures a tauri::command attribute; teach the extractor which IPC name it produces`,
    );
  }
  assert.ok(
    registered.length >= MINIMUM_REGISTERED_COMMANDS,
    `extraction found only ${registered.length} registered commands, below the ${MINIMUM_REGISTERED_COMMANDS} floor: the handler list is being under-read, and a ledger written from an under-read list reviews nothing`,
  );
  assert.equal(new Set(registered).size, registered.length, "duplicate command registration");
  assert.equal(new Set(REVIEWED_TAURI_COMMANDS).size, REVIEWED_TAURI_COMMANDS.length, "duplicate ledger entry");
  assert.deepEqual([...generated].sort(), [...functions].sort(), "command functions and macro handler list diverged");
  assert.deepEqual([...registered].sort(), [...REVIEWED_TAURI_COMMANDS].sort(), "update the security ledger");
});

test("the enforced permission chain holds end to end: registered, classified, granted, enabled", () => {
  // SEC-IPC-001. There are four statements of what this app exposes and they have to agree, because
  // each one is load-bearing in a different place. `generate_handler!` decides what exists;
  // security/command-policy.json is what a human reviews and what build.rs feeds into the ACL
  // manifest; capabilities/main.json is what the runtime actually grants; tauri.conf.json decides
  // which capability files are live at all. A gap anywhere in that chain is silent: a command
  // missing from the policy is denied everywhere with no compile error, and a capability file that
  // is never enabled looks like a granted permission while granting nothing.
  //
  // The runtime half of this is proved separately, in src-tauri/tests/command_acl.rs, which asks
  // the real RuntimeAuthority rather than reading these files. This test is the drift guard; that
  // one is the behaviour proof. Neither replaces the other.
  const policy: { command: string; risk: string; surfaces: string[] }[] =
    JSON.parse(readFileSync(join(nativeDir, "..", "security", "command-policy.json"), "utf8"));
  const capability = JSON.parse(readFileSync(join(nativeDir, "..", "capabilities", "main.json"), "utf8"));
  const config = JSON.parse(readFileSync(join(nativeDir, "..", "tauri.conf.json"), "utf8"));

  const registered = allRegisteredCommands();
  const classified = policy.map((entry) => entry.command);
  assert.equal(new Set(classified).size, classified.length, "duplicate command-policy entry");
  assert.deepEqual(
    [...classified].sort(),
    [...registered].sort(),
    "security/command-policy.json and the handler list diverged: an unclassified command is denied everywhere, and a classified one that no longer exists is a stale review",
  );

  // Surfaces are window labels, and a window label is a security identity. An unknown one here
  // would be granted to nothing and read as though it were a boundary.
  for (const entry of policy) {
    assert.ok(entry.risk && typeof entry.risk === "string", `${entry.command} has no risk class`);
    assert.ok(Array.isArray(entry.surfaces) && entry.surfaces.length > 0, `${entry.command} names no surface`);
    for (const surface of entry.surfaces) {
      assert.ok(
        ["main", "security-approval"].includes(surface),
        `${entry.command} names unknown surface ${surface}`,
      );
    }
  }

  // The app permissions in the capability are exactly the commands classified for that window.
  // Core and plugin permissions carry a prefix and are governed by their own upstream manifests.
  const granted = capability.permissions.filter((p: string) => p.startsWith("allow-") && !p.includes(":"));
  const expected = policy
    .filter((entry) => entry.surfaces.includes("main"))
    .map((entry) => `allow-${entry.command.replace(/_/g, "-")}`);
  assert.deepEqual(
    [...granted].sort(),
    [...expected].sort(),
    "capabilities/main.json and the command policy disagree about what the main window may invoke",
  );

  // SEC-IPC-003. Explicit enablement, so a capability file cannot become live by being dropped in
  // the directory, and a file that is present but unlisted cannot be mistaken for an active grant.
  const enabled: string[] = config.app.security.capabilities;
  assert.ok(Array.isArray(enabled) && enabled.length > 0, "tauri.conf.json must list capabilities explicitly");
  const onDisk = readdirSync(join(nativeDir, "..", "capabilities"))
    .filter((name) => extname(name) === ".json")
    .map((name) => JSON.parse(readFileSync(join(nativeDir, "..", "capabilities", name), "utf8")).identifier);
  assert.deepEqual([...onDisk].sort(), [...enabled].sort(), "a capability file is present but not enabled, or enabled but absent");
  assert.ok(enabled.includes(capability.identifier), "the main capability must be enabled");
  for (const window of capability.windows) {
    assert.notEqual(window, "*", "a wildcard window scope grants every future window at once");
  }
});

test("the frontend invokes only registered, security-classified literal commands", () => {
  const registered = new Set(allRegisteredCommands());
  const reviewed = new Set<string>(REVIEWED_TAURI_COMMANDS);
  const sources = frontendSources(sourceDir);
  // An aliased import would rename every call through it past the marker below, which is this
  // file's own blind spot one level down: a scan that finds nothing looks exactly like a scan that
  // finds everything. The wrapper in `diagnostics.ts` is the one sanctioned indirection.
  for (const source of sources) {
    assert.doesNotMatch(
      source,
      /import\s*\{[^}]*\binvoke\s+as\b/,
      "an aliased invoke import hides its call sites from this audit",
    );
  }
  const invoked = sources.flatMap(invokedCommands);
  assert.ok(
    invoked.length >= MINIMUM_FRONTEND_INVOCATIONS,
    `scan found only ${invoked.length} frontend IPC calls, below the ${MINIMUM_FRONTEND_INVOCATIONS} floor: call sites are being missed rather than audited`,
  );
  for (const command of invoked) {
    assert.ok(registered.has(command), `frontend invokes unregistered command: ${command}`);
    assert.ok(reviewed.has(command), `frontend invokes unreviewed command: ${command}`);
  }
});

test("save_group_file's signature cannot carry a path from the renderer", () => {
  // "Save as" must keep the native side as the only source of a destination: the dialog runs in
  // native code and the renderer sends only a flag. Pin the exact parameter list so a path,
  // folder or destination parameter cannot be added unnoticed.
  const source = readFileSync(bridgePath, "utf8");
  const start = source.indexOf("async fn save_group_file(");
  assert.ok(start > 0, "save_group_file is declared in lib.rs");
  const close = source.indexOf(") -> Result<SavedFileResult, String>", start);
  assert.ok(close > start, "save_group_file's signature parses");
  // Split on top-level commas only: `State<'_, AppState>` carries one inside its generics.
  const list = source.slice(start + "async fn save_group_file(".length, close);
  const parts: string[] = [];
  let depth = 0, current = "";
  for (const char of list) {
    if (char === "<") depth += 1;
    if (char === ">") depth -= 1;
    if (char === "," && depth === 0) {
      parts.push(current);
      current = "";
    } else current += char;
  }
  parts.push(current);
  const params = parts
    .map((part) => part.trim())
    .filter(Boolean)
    .map((part) => part.split(":")[0].trim());
  // PR #56 added `replace_older`, "Replace my older saved copy": a flag, like `save_as`. Native
  // replaces only a copy its sealed saved-files list names and proves is its own and unchanged.
  assert.deepEqual(params, [
    "app", "state", "server", "cid", "name", "resume", "expected_intent", "operation", "fresh_copy", "save_as",
    "replace_older", "expected_context", "manifest_version",
  ]);
  for (const param of params) {
    assert.doesNotMatch(param, /path|folder|dir|destination|location|target/i, param);
  }
  const saveAs = source.slice(start, close);
  assert.match(saveAs, /expected_context:\s*Option<String>/, "V2 saves bind the original admission");
  assert.match(saveAs, /save_as:\s*Option<bool>/, "Save as is a flag, never a value");
  assert.match(saveAs, /replace_older:\s*Option<bool>/, "replace older is a flag, never a value");
});

test("saved-files list commands accept identifiers and bounded settings", () => {
  // PR #56: no path, folder or name can reach native through them.
  const source = readFileSync(new URL("../src-tauri/src/saved_files.rs", import.meta.url), "utf8");
  for (const [command, expected] of [
    ["get_saved_files", ["app", "state", "server"]],
    ["check_saved_files", ["state", "server"]],
    ["reveal_saved_file", ["state", "server", "entry"]],
    ["forget_saved_file", ["state", "server", "entry", "expected_context"]],
    ["reset_saved_files", ["state", "server"]],
    ["get_saved_files_limit", ["state", "server"]],
    ["set_saved_files_limit", ["state", "server", "limit", "apply", "expected_forgets"]],
  ] as const) {
    const start = source.indexOf(`pub(super) async fn ${command}(`);
    assert.ok(start > 0, `${command} is declared`);
    const close = source.indexOf(") -> Result<", start);
    const list = source.slice(start + `pub(super) async fn ${command}(`.length, close);
    const params: string[] = [];
    let depth = 0, current = "";
    for (const char of list) {
      if (char === "<") depth += 1;
      if (char === ">") depth -= 1;
      if (char === "," && depth === 0) { params.push(current); current = ""; } else current += char;
    }
    params.push(current);
    assert.deepEqual(params.map((p) => p.trim()).filter(Boolean).map((p) => p.split(":")[0].trim()), expected, command);
  }
  assert.match(source, /async fn reveal_saved_file\([^)]*entry: String/);
});

test("every non-bootstrap native command visibly crosses the unlocked-session gate", () => {
  const segments = commandSegments(nativeSources());
  // Commands that must work before, or without, an unlocked session. The log_ui pair is here for
  // the same reason the vault ones are: a log that only works once you are unlocked cannot record
  // unlock failing, and cannot record the startup errors that leave a user with a blank window,
  // which is exactly when they most need something to send. Both write into the local diagnostics
  // pipeline and nothing else, both are bounded, and both are rate-limited natively.
  const bootstrap = new Set([
    "vault_exists",
    "unlock",
    "resume_session",
    "lock_session",
    // This command is the lock boundary for OS close, including an already-visible vault gate. Its
    // focused Rust tests prove native locking precedes either deferral or acknowledged destroy.
    "close_vault_window",
    // Idempotent, reveals no token-existence bit, and only removes bounded native work.
    "cancel_inline_download",
    // Exact native revocation/settlement survives UI lock. No fresh work or existence bit.
    "end_call_mapping_owner", "unmap_call_port", "end_voice_owner", "settle_voice_crypto", "settle_voice_join_key",
    // These commands first recover only an already-retained original terminal
    // result. Their fresh branches independently cross UI admission; ACK and
    // settlement create no key/Root/SDK work or replacement authority. Actual
    // native regressions cover both lock orderings and retained +/- results.
    "activate_admitted_voice_owner", "publish_admitted_voice_join_key",
    "acknowledge_admitted_voice_activation", "acknowledge_admitted_voice_key_publication",
    "settle_admitted_voice_join_key",
    // Original-owner channel closure/collection remain callable after lock/End. Native admits
    // no fresh effect and reports success only for actually drained, permanently closed setup.
    "settle_voice_channel_setup", "collect_voice_channel",
    "settle_admitted_voice_channel_setup", "collect_admitted_voice_channel",
    "observe_admitted_voice_channel", "acknowledge_admitted_voice_channel",
    // Own original-channel public work history is needed to recover unseen Pending after
    // End/lock. Native verifies the retained owner/executor and admits no new effect/data.
    "read_voice_channel_work",
    "log_ui",
    "log_ui_batch",
    "record_ui_events",
  ]);
  // Helpers that cross the gate on a command's behalf. Each one is verified to do so by the test
  // below, so recognising it here extends the guarantee transitively rather than punching a hole
  // in it. A helper added to this list without that proof would silently exempt every command
  // that calls it, which is the failure mode this whole test exists to prevent.
  //
  // `op.actor` is the diagnostics-aware wrapper: it fetches the actor and binds it to the calling
  // operation's trace in one act, so a command cannot get one without the other. It reaches the
  // gate through `actor_of`, and the test below checks that it does rather than assuming it.
  //
  // `unlocked_ui_session_generation` is the gate the module commands reach first: it takes the
  // commit lock, checks the session and returns the generation the rest of the operation is fenced
  // against. It reaches `require_unlocked_session` directly, and the test below checks that rather
  // than assuming it.
  const gatekeepers =
    "actor_of|actor_instance_of|server_actor_of|require_unlocked_session|require_ui_session_generation|unlocked_ui_session_generation|channel_target|op\\.actor";
  // Helpers trusted only inside the module that defines them.
  //
  // `invoke` is far too bare a name to trust everywhere: `lib.rs` already contains the token
  // `invoke(` in prose, and one doc comment landing inside a segment would exempt a command that
  // never gates at all. The Studio commands do gate, through their module's single custody fence,
  // and the test below proves that fence reaches the shared helper. Scoping the name to the file
  // that defines it keeps the audit honest in both directions.
  const moduleGatekeepers = new Map([
    ["studio.rs", "invoke|invoke_custody"],
    // These modules expose the bounded Gate 4 overlay surface. Their commands either create an
    // `InvokeContext` themselves for a multi-visit operation, or delegate to one of the named
    // helpers whose complete path to that context is proved below. Keep the names module-scoped:
    // `invoke_control` in an unrelated file must not accidentally become a session bypass.
    ["studio/copy.rs", "InvokeContext::new|invoke_control"],
    ["studio/lifecycle.rs", "invoke_control|invoke_archive|two_visit_archive"],
    ["studio/recovery.rs", "invoke_control|invoke_custody"],
    ["studio/fault.rs", "invoke_control"],
    ["studio/inspection.rs", "read"],
  ]);
  for (const [command, { file, segment }] of segments) {
    if (bootstrap.has(command)) continue;
    const local = moduleGatekeepers.get(file);
    assert.match(
      segment,
      new RegExp(`(?:${local ? `${gatekeepers}|${local}` : gatekeepers})\\s*\\(`),
      `${command} does not visibly cross the native session gate`,
    );
  }
});

test("the synchronous privileged router has a separately reviewed original-scope session fence", () => {
  const sources = nativeSources();
  manualCommands(sources); // also verifies the installed real wrapper and exact closed names
  const router = sources.get("admin_chat_ledger/mod.rs")!;
  const capture = router.slice(router.indexOf("fn capture("), router.indexOf("enum Request"));
  assert.match(capture, /keep_session::current\(state, generation\)/);
  assert.match(capture, /state\.servers\.try_lock\(\)/);
  assert.match(capture, /entry\.files\.scope\(account\)/);
  const execute = router.slice(router.indexOf("async fn execute("), router.indexOf("async fn execute_actor("));
  assert.match(execute, /require_ui_session_generation\(state, captured\.generation\)/);
  assert.match(execute, /origin\.cancelled\(\)/);
  const publish = router.slice(router.indexOf("async fn publish("), router.indexOf("pub(super) fn with_commands"));
  assert.match(publish, /require_ui_session_generation\(state, captured\.generation\)/);
  assert.match(publish, /entry\.actor\.same_instance\(&captured\.actor\)/);
  assert.match(publish, /captured\.origin\.is_cancelled\(\)/);
  // This is intentionally a source drift guard, not an authentication proof. The native
  // MockRuntime and barrier tests execute Tauri dispatch, both lock orders and Actor custody.
});

/**
 * The gate-crossing helpers have to actually cross the gate.
 *
 * The test above trusts them on a command's behalf, so if one of them ever stopped calling
 * `require_unlocked_session` every command that delegates to it would silently become
 * unauthenticated while the audit kept passing. That is a worse outcome than having no audit,
 * because it looks like one.
 */
test("every helper the session-gate audit trusts does the checking itself", () => {
  const bridge = readFileSync(bridgePath, "utf8");
  for (const helper of [
    "actor_of",
    "actor_instance_of",
    "channel_target",
    "require_ui_session_generation",
    "unlocked_ui_session_generation",
  ]) {
    const start = bridge.indexOf(`async fn ${helper}(`);
    assert.ok(start > 0, `${helper} is trusted by the audit but does not exist`);
    // The body runs to the next top-level item; enough to see what it calls.
    const end = bridge.indexOf("\n}", start);
    const body = bridge.slice(start, end);
    assert.match(
      body,
      /require_unlocked_session\s*\(/,
      `${helper} is trusted to gate commands but never checks the session`,
    );
  }

  // `op.actor` is a method rather than a free function, so it is found and bounded differently.
  // It gates transitively, through `actor_of`, which the loop above has just proved does the
  // checking. Trusting it in the audit without proving this link is what would turn a passing
  // audit into a false one.
  const method = bridge.indexOf("    async fn actor(&self, state: &AppState");
  assert.ok(method > 0, "op.actor is trusted by the audit but does not exist");
  const body = bridge.slice(method, bridge.indexOf("\n    }", method));
  assert.match(
    body,
    /actor_of\s*\(/,
    "op.actor is trusted to gate commands but never reaches a helper that checks the session",
  );

  // The Studio modules gate transitively too, and the chain is one link longer. `invoke_custody`
  // is the single Ready/lease/session fence both Studio entry points funnel through, and `invoke`
  // and `invoke_control` are one-call wrappers around it. Trusting those three names in the audit
  // above without proving each link is exactly what would turn a passing audit into a false one:
  // the fourteen Studio commands would then be classified, counted, and checked against nothing.
  const studio = readFileSync(join(nativeDir, "studio.rs"), "utf8");
  const recovery = readFileSync(join(nativeDir, "studio", "recovery.rs"), "utf8");
  const inspection = readFileSync(join(nativeDir, "studio", "inspection.rs"), "utf8");
  const lifecycle = readFileSync(join(nativeDir, "studio", "lifecycle.rs"), "utf8");
  // `InvokeContext::background` is the same context with a lower inline-slot priority (it leaves
  // one slot for a Save); both constructors are proved below to go through the one constructor
  // that establishes the unlocked session.
  const chain = [
    ["studio.rs", studio, "invoke_custody", "InvokeContext::(?:new|background)"],
    ["studio.rs", studio, "invoke", "invoke_custody"],
    ["studio/recovery.rs", recovery, "invoke_control", "invoke_custody"],
    ["studio/inspection.rs", inspection, "read(", "read_with"],
    ["studio/inspection.rs", inspection, "read_with", "InvokeContext::(?:new|background)"],
    // Archive/export are two-visit operations. They retain one context across the detached
    // rebuild so both custody visits and the final delivery fence belong to the same session.
    ["studio/lifecycle.rs", lifecycle, "two_visit_archive", "InvokeContext::new"],
    ["studio/lifecycle.rs", lifecycle, "invoke_archive", "invoke_custody"],
  ] as const;
  for (const [file, source, helper, reaches] of chain) {
    const start = source.indexOf(`async fn ${helper}`);
    assert.ok(start > 0, `${file}: ${helper} is trusted by the audit but does not exist`);
    const end = source.indexOf("\n}", start);
    assert.match(
      source.slice(start, end),
      new RegExp(`${reaches}\\s*\\(`),
      `${file}: ${helper} is trusted to gate Studio commands but never reaches ${reaches}`,
    );
  }
  const contextStart = studio.indexOf("impl InvokeContext {");
  assert.ok(contextStart > 0, "original Studio operation context exists");
  const context = studio.slice(contextStart, studio.indexOf("\n}", contextStart));
  assert.match(context, /unlocked_ui_session_generation\s*\(/,
    "original operation context must establish the unlocked session");
  // Every public constructor is a thin wrapper over the one that establishes the session, and that
  // one does so before it claims a slot or looks up the actor.
  const fnBody = (name: string) => {
    const at = context.indexOf(`async fn ${name}(`);
    assert.ok(at >= 0, `InvokeContext::${name} exists`);
    return context.slice(at, context.indexOf("\n    }", at));
  };
  for (const wrapper of ["new", "background"]) {
    assert.match(fnBody(wrapper), /Self::claiming\s*\(/, `InvokeContext::${wrapper} must go through the session-establishing constructor`);
  }
  const claiming = fnBody("claiming");
  const session = claiming.search(/unlocked_ui_session_generation\s*\(/);
  assert.ok(session >= 0 && session < claiming.search(/claim_(?:internal|background)_inline_download\s*\(/) && session < claiming.search(/actor_instance_of\s*\(/),
    "the unlocked session is established before a slot is claimed or the actor is looked up");
});

test("instrumented actor handles can only be trace-bound through Operation", () => {
  const bridge = readFileSync(bridgePath, "utf8");
  const calls = [...bridge.matchAll(/\.with_trace\s*\(/g)];
  assert.equal(
    calls.length,
    1,
    "a direct with_trace call can pass the canonical H(raw) instead of the actor token and split correlation",
  );
  const method = bridge.indexOf("    fn bind_actor(&self, actor: ServerActor)");
  assert.ok(method > 0, "Operation.bind_actor is the single trace-binding gateway");
  const body = bridge.slice(method, bridge.indexOf("\n    }", method));
  assert.match(body, /actor\.with_trace\(self\.actor_trace\.0\)/);
  assert.match(
    bridge,
    /op\.bind_actor\(entry\.actor\.clone\(\)\)/,
    "multi-server backup snapshots must bind each actor to the operation",
  );
});
