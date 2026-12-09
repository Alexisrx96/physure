# Installing physure

physure is several independent packages sharing one Rust core. Pick the one(s) you need —
none of them require the others.

| I want to... | Install |
|---|---|
| Run `.phs` scripts from the terminal, no Python involved | [`phs` CLI](#phs-cli--the-fastest-way-in) |
| Use unit-aware quantities from Python (NumPy/PyTorch/JAX) | [Python package](#python) |
| Use the physics engine from a Rust project | [Rust crate](#rust) |
| Use it from a JVM project | [Java / Maven Central](#java) |
| Use it from Node.js or a JS/TS bundler | [JavaScript / TypeScript (WASM)](#javascript--typescript-wasm) |
| Get syntax highlighting, live evaluation, hover docs in VS Code | [VS Code extension](#vs-code-extension) |

---

## `phs` CLI — the fastest way in

`phs` is a single native binary. It has no Python or Node dependency. There are three ways to
get it: the repository's install scripts, a prebuilt archive from GitHub Releases, or `cargo`.

### Install scripts (from the repository)

The scripts live in [`scripts/`](scripts/). Each one detects your OS/architecture, downloads the
matching archive from the latest [`core-v*` GitHub Release](https://github.com/Alexisrx96/physure/releases)
(falling back to `cargo install` when there is no prebuilt binary for your platform), and installs
both `phs` and `physure-lsp` (the language server) into `~/.local/bin`
(`%USERPROFILE%\.local\bin` on Windows). Add that directory to your `PATH` if it isn't already.

**macOS / Linux** (the script is a bash script, so pipe it to `bash`, not `sh`):

```bash
curl -fsSL https://raw.githubusercontent.com/Alexisrx96/physure/main/scripts/install.sh | bash
```

**Windows (PowerShell):**

```powershell
irm https://raw.githubusercontent.com/Alexisrx96/physure/main/scripts/install.ps1 | iex
```

**Windows (cmd.exe):**

```cmd
curl -fsSL https://raw.githubusercontent.com/Alexisrx96/physure/main/scripts/install.cmd -o install.cmd && install.cmd
```

> **Not working today:** the same scripts are advertised at `https://physure.irvintorres.com/`,
> but as of 2026-12-09 that site serves a different `install.sh` and `install.ps1` (they fetch
> release asset names that do not exist) and answers 404 for `install.cmd`. Use the
> `raw.githubusercontent.com` URLs above until the site is fixed.

Verify it worked:

```bash
phs --help
```

Update later with `phs upgrade` (`phs upgrade --nightly` follows `main`); it updates `phs` and
`physure-lsp`.

### Manual download

Prebuilt archives for Linux (x86_64/aarch64), macOS (x86_64/aarch64), and Windows (x86_64) are
attached to every [`core-v*` release](https://github.com/Alexisrx96/physure/releases) (not to the
`v*` Python release) as `phs-linux-x86_64.tar.gz`, `phs-linux-aarch64.tar.gz`,
`phs-macos-x86_64.tar.gz`, `phs-macos-aarch64.tar.gz` and `phs-windows-x86_64.zip`. Extract and
put `phs` (and optionally `physure-lsp`) on your `PATH`.

### Via `cargo`

If you already have a Rust toolchain:

```bash
cargo install --git https://github.com/Alexisrx96/physure physure-cli --bin phs --locked
cargo install --git https://github.com/Alexisrx96/physure physure-lsp --locked   # optional: language server
```

The `physure-cli` and `physure-lsp` crates are not published on crates.io (only `physure` is);
install them from the repository as above. Set `PHS_BRANCH=<branch>` before running an install
script to have it build from a specific branch instead of downloading a release binary — useful
for testing unreleased changes.

---

## Python

```bash
pip install physure            # Rust-compiled wheel, zero other runtime dependencies
pip install "physure[numpy]"   # + NumPy/SciPy/Numba acceleration
pip install "physure[torch]"   # + PyTorch backend
pip install "physure[jax]"     # + JAX backend
pip install "physure[all]"     # everything
```

```python
from physure import Q_
print((Q_(10, "km") / Q_(2, "hr")).to("m/s"))
```

See the [Python package README](physure-python/README.md) for the full API.

---

## Rust

```toml
[dependencies]
physure = "0.5"
```

The crate is pure Rust with no FFI dependencies — it's the same engine that backs the Python
package and the `phs` CLI. See the [Rust crate README](physure-core/README.md) (note: the
crate's directory is `physure-core/`, but the published package is always named `physure`).

---

## Java

Published to Maven Central as `io.github.alexisrx96:physure` (note: the module's directory is
`physure-java/`, but the published artifactId is always `physure`):

```xml
<dependency>
    <groupId>io.github.alexisrx96</groupId>
    <artifactId>physure</artifactId>
    <version>0.5.0</version>
</dependency>
```

The jar bundles prebuilt natives for Linux (x86_64, aarch64), macOS (x86_64, aarch64) and
Windows (x86_64) — no
`-Djava.library.path` setup needed. Requires Java 8+. See the
[Java bindings README](physure-java/README.md) for usage examples.

---

## JavaScript / TypeScript (WASM)

Published to npm as [`physure`](https://www.npmjs.com/package/physure) with prebuilt WebAssembly
targets for both Node.js and JS/TS bundlers (plus `.d.ts` TypeScript declarations):

```bash
npm install physure
```

See the [WASM bindings README](physure-wasm/README.md) for usage examples.

---

## VS Code extension

Search for **Physure (PHS) Support** in the VS Code / Cursor / VSCodium marketplace, or open the
[Marketplace page](https://marketplace.visualstudio.com/items?itemName=irvintorres.vsc-physure).

> **Note:** the extension's *execution, live-preview, and export* features currently shell out
> to a Python environment with the `physure` package installed (see
> [Python](#python) above) — the extension will prompt you to install it if it's missing, or you
> can point it at an existing virtualenv via the `vsc-physure.pythonPath` setting. Syntax
> highlighting, diagnostics, and hover docs come from the native `physure-lsp` server and work
> without Python.

### Windows: "Physure Language Server (Rust) client: couldn't create connection" / `spawn UNKNOWN`

`physure-lsp.exe` isn't code-signed (we don't have a paid code-signing certificate yet), and
**Windows Smart App Control** silently blocks unsigned binaries it doesn't recognize — VS Code
just reports the generic `spawn UNKNOWN`. Running the exe directly shows the real reason:
`"An Application Control policy blocked this file"`.

Check whether Smart App Control is on:

```powershell
Get-ItemProperty -Path 'HKLM:\SYSTEM\CurrentControlSet\Control\CI\Policy' -Name VerifiedAndReputablePolicyState
```

If it returns `1`, self-sign the binary so your machine trusts it (free, but only trusts *your*
copy — repeat after every rebuild/reinstall of `physure-lsp`):

```powershell
# 1. Create a code-signing certificate (once)
$cert = New-SelfSignedCertificate -Type CodeSigningCert -Subject "CN=Physure Local Dev" `
  -CertStoreLocation Cert:\CurrentUser\My -KeyExportPolicy Exportable -KeyUsage DigitalSignature `
  -FriendlyName "Physure Local Dev Code Signing" -NotAfter (Get-Date).AddYears(5)

# 2. Trust it locally (current user only, no admin required)
Export-Certificate -Cert $cert -FilePath "$env:TEMP\physure-dev.cer" | Out-Null
certutil -user -addstore Root "$env:TEMP\physure-dev.cer"
certutil -user -addstore TrustedPublisher "$env:TEMP\physure-dev.cer"

# 3. Sign the binary (needs signtool.exe from the Windows SDK)
signtool sign /sha1 $cert.Thumbprint /fd SHA256 /tr http://timestamp.digicert.com /td SHA256 `
  "$HOME\.local\bin\physure-lsp.exe"   # or "$HOME\.cargo\bin\physure-lsp.exe" if you used cargo install
```

Reload VS Code and the LSP should connect. Once we can afford a real code-signing certificate
(or set up [Microsoft Trusted Signing](https://learn.microsoft.com/en-us/azure/trusted-signing/overview)),
prebuilt release binaries will ship pre-signed and this step won't be necessary.

---

## Building from source

Clone the whole workspace to build every component yourself:

```bash
git clone https://github.com/Alexisrx96/physure
cd physure

# Rust workspace (physure crate, phs CLI, physure-lsp)
cargo build --release --workspace

# Python package
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh   # Rust, if needed
cd physure-python
uv sync --all-extras --dev
uv run maturin develop --release
```
