# Yokai desktop

On first launch, select **New Instance** to create a local Instance. Yokai
starts its pinned companion runtime and saves enrollment after it authenticates
and confirms the runtime is running. If setup is interrupted, select **Check
setup** to check the original launch. An existing enrollment opens as before.

**Pre-alpha.** The desktop enrollment, restoration records and native
bridge types may change between revisions. Use disposable test data and
build the runtime and desktop from the same source revision.

After setup, press **Ctrl+W** or use the window Close button to hide Yokai in
the Windows tray and leave the runtime running. Ctrl+W also works while the
message box has focus. Choose **Open Yokai** from the tray to return to your
conversation. Yokai checks the connection before enabling **Send** and
reconnects if the idle session expired.

For an Instance created with **New Instance**, a headless supervisor can
restart the runtime once after a confirmed process exit, including while the
window is hidden. After recovery, Yokai reconnects to the same Instance.
**Connected · Supervision unavailable** means the recovered runtime is
connected and Yokai could not verify the record needed to replace its
supervisor.

For the opt-in Ollama development build, build the companion runtime with
the `ollama-desktop` feature and set `YOKAI_OLLAMA_MODEL` to the exact local
model tag during that build. Pin and ship that runtime as the desktop's
companion. It uses a trusted, local-only Ollama server at
`127.0.0.1:11434` for each submitted message. A provider failure surfaces
as a failed turn. Ordinary builds continue to use the deterministic fake.

Before submitting, select an installed local model and disable cloud
features in the Ollama server. Set `OLLAMA_NO_CLOUD=1` in the environment
that launches Ollama, or set `"disable_ollama_cloud": true` in
`~/.ollama/server.json`. Restart Ollama and verify its startup log shows
`Ollama cloud disabled: true`. Connection to loopback relies on that
server configuration for local-only inference.
[Ollama local-only setup](https://docs.ollama.com/faq#how-do-i-disable-ollamas-cloud-features)

Choose **File > Shut down runtime** to stop the runtime. Yokai checks the
connection and can refresh an expired session on the same runtime. Use
**Quit Yokai** to exit after the app shows **Runtime stopped**. **Runtime
shutdown could not be confirmed** means the outcome remains uncertain.

Choose **Quit Yokai** from the tray or the **File** menu, or press **Ctrl+Q**
to shut down the local runtime and exit Yokai. If you quit during a reconnect
with no unresolved turn, Yokai waits for the reconnect to finish before
requesting shutdown. Yokai exits after it confirms shutdown.

## Enrollment

For a pre-enrolled Instance, trusted setup prepares the runtime and desktop
enrollment. See the [local runtime contract](../../docs/m1-local-runtime.md#enrollment-and-trust) for the
mutual executable pins, Instance identity, and process ownership requirements.

Place `enrollment.json` in the desktop's application-local data directory
(`%LOCALAPPDATA%\com.useyokai.desktop` on Windows). Supply the admitted WebView2
version, the existing runtime control directory, and the desktop's pin for the runtime.

```json
{
  "version": 1,
  "webview_version": "<admitted WebView2 version>",
  "runtime": {
    "control": "<absolute runtime control directory>",
    "enrollment": {
      "peer_image": "<absolute runtime executable path>",
      "peer_sha256": "<lowercase SHA-256 of that executable>",
      "instance": "<canonical Instance ID>"
    }
  }
}
```

Create ordinary `client`, `profile`, and `evidence` directories beneath
`instances/<Instance ID>` in that application-local data directory. Use the
same enrolled Instance and directories for both launches. The desktop guards
the client directory, reads and writes its restoration record there, and creates
a separate diagnostics file for each launch.

## Renderer checks

Run these from `apps/desktop` after installing the locked npm dependencies.

```powershell
npm.cmd run format
npm.cmd run format:check
npm.cmd run lint
```

Biome formats hand-written Svelte, TypeScript, and CSS under `src`. Use
`format` to write changes and `format:check` to check formatting in place.
The native contract generator owns `src/generated`. The lint command reports
advisory findings and can exit with errors while the baseline is under review.

After generating the typed contract using the build steps below, run
`npm.cmd run check` for Svelte and TypeScript diagnostics.

## Build

Use the [pinned Windows toolchain and offline prerequisites](../../CONTRIBUTING.md).
The desktop build was checked with Node.js 22.20.0 and npm 10.9.3. It uses
separate native and renderer lockfiles. From this directory, populate the
desktop caches once with network access.

```powershell
cargo fetch --manifest-path native/Cargo.toml --locked --target x86_64-pc-windows-msvc
npm.cmd ci --ignore-scripts --no-audit --no-fund
```

With the caches available, generate the typed frontend contract, build the
packaged renderer, and build the host.

```powershell
New-Item -ItemType Directory -Force src/generated
cargo run --manifest-path native/Cargo.toml -p yokai-desktop-contract --bin export-desktop-contract --features bindings --frozen --locked --offline -- src/generated/desktop-contract.ts
npm.cmd ci --offline --ignore-scripts --no-audit --no-fund
node node_modules/vite/bin/vite.js build
cargo build --manifest-path native/Cargo.toml -p yokai-desktop --bin yokai-desktop --target x86_64-pc-windows-msvc --frozen --locked --offline
```

For first-run support in a development build, build the companion runtime
from the same revision and embed its SHA-256 in the desktop at build time.
From this directory, with the default Cargo target directories:

```powershell
cargo build --manifest-path ../../Cargo.toml -p yokai-exec --bin yokai-runtime --target x86_64-pc-windows-msvc --frozen --locked --offline
$runtime = Resolve-Path '../../target/x86_64-pc-windows-msvc/debug/yokai-runtime.exe'
$env:YOKAI_RUNTIME_SHA256 = (Get-FileHash -LiteralPath $runtime).Hash.ToLowerInvariant()
cargo build --manifest-path native/Cargo.toml -p yokai-desktop --bin yokai-desktop --target x86_64-pc-windows-msvc --frozen --locked --offline
Copy-Item -LiteralPath $runtime -Destination 'native/target/x86_64-pc-windows-msvc/debug/yokai-runtime.exe'
```

The first-run build expects `yokai-runtime.exe` alongside the desktop
executable. Keep the binaries together. A setup whose launch identity
cannot be confirmed stays on the recovery screen for investigation.

After building the renderer, run the automated native desktop checks with
a fresh local directory for synthetic restoration records. The tests retain
their fixtures for inspection.

```powershell
$HostFixture = Join-Path ([System.IO.Path]::GetTempPath()) ("yokai-desktop-tests-" + [guid]::NewGuid().ToString('N'))
$env:YOKAI_HOST_TEST_ROOT = (New-Item -ItemType Directory -Path $HostFixture).FullName
cargo test --manifest-path native/Cargo.toml --workspace --target x86_64-pc-windows-msvc --frozen -j 4
```
