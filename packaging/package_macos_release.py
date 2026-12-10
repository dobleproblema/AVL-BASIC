"""Build the macOS ARM64 ZIP with an icon on the Finder launcher."""

from __future__ import annotations

import argparse
import json
import os
import platform
import shutil
import stat
import struct
import subprocess
import tempfile
from pathlib import Path

from package_windows_release import (
    ROOT, RELEASE_DIR, build_html_manuals, build_html_readme, copy_tree,
    documentation_tools, language_version,
)
from release_build import ReleaseBinary, copy_release_binary, file_sha256


TARGET = "aarch64-apple-darwin"
MINIMUM_MACOS_VERSION = 12
MACOS_BUILD_VERSION = 0x32
CODE_SIGNATURE = 0x1D
DYLIB_LOAD_COMMANDS = {0xC, 0x80000018, 0x8000001F, 0x20, 0x80000023}
FINDER_LAUNCHER = "AVL BASIC.command"
LAUNCHER_SCRIPT = b"""#!/bin/sh
CDPATH= cd -- "$(/usr/bin/dirname -- "$0")" || exit 1
exec ./avl-basic "$@"
"""


def deployment_target(binary: Path) -> str:
    data = binary.read_bytes()
    if len(data) < 32 or struct.unpack_from("<4I", data) != (0xFEEDFACF, 0x0100000C, 0, 2):
        raise ValueError("Expected an ARM64 Mach-O executable")

    commands, command_bytes = struct.unpack_from("<2I", data, 16)
    cursor = 32
    end = cursor + command_bytes
    if end > len(data):
        raise ValueError("Truncated Mach-O load commands")
    minimum = None
    signed = False
    libraries = []
    for _ in range(commands):
        if cursor + 8 > end:
            raise ValueError("Truncated Mach-O load command")
        command, length = struct.unpack_from("<2I", data, cursor)
        next_command = cursor + length
        if length < 8 or next_command > end:
            raise ValueError("Invalid Mach-O load command length")
        if command == MACOS_BUILD_VERSION and length >= 24:
            system, version = struct.unpack_from("<2I", data, cursor + 8)
            if system != 1 or minimum is not None:
                raise ValueError("Expected a single macOS deployment target")
            minimum = f"{version >> 16}.{(version >> 8) & 255}.{version & 255}"
        if command == CODE_SIGNATURE and length >= 16:
            offset, size = struct.unpack_from("<2I", data, cursor + 8)
            signed = (
                size >= 12 and end <= offset <= len(data) - size
                and data[offset:offset + 4] == b"\xfa\xde\x0c\xc0"
            )
        if command in DYLIB_LOAD_COMMANDS:
            if length < 24:
                raise ValueError("Invalid Mach-O dylib command")
            name_offset = struct.unpack_from("<I", data, cursor + 8)[0]
            if not 24 <= name_offset < length:
                raise ValueError("Invalid Mach-O dylib name offset")
            name, terminator, _ = data[cursor + name_offset:next_command].partition(b"\0")
            if not terminator:
                raise ValueError("Unterminated Mach-O dylib name")
            libraries.append(name.decode("utf-8"))
        cursor = next_command

    if cursor != end or not minimum or not signed:
        raise ValueError("The executable needs a macOS deployment target and a code signature")
    if not libraries or any(
        not name.startswith(("/usr/lib/", "/System/Library/Frameworks/")) for name in libraries
    ):
        raise ValueError(f"Expected only macOS system libraries, found {libraries}")
    return minimum


def verify_version(binary: Path, version: str, receipt: Path | None, digest: str) -> None:
    if receipt is not None:
        record = json.loads(receipt.read_text(encoding="utf-8"))
        if not isinstance(record, dict) or (
            record.get("target"), record.get("version"), record.get("binary_sha256"),
        ) != (TARGET, version, digest):
            raise ValueError("The build receipt does not match the binary, target, or package version")
        commit = record.get("source_commit")
        if commit and (ROOT / ".git").exists():
            head = subprocess.run(
                ["git", "rev-parse", "HEAD"], cwd=ROOT, capture_output=True, text=True, check=True,
            ).stdout.strip()
            if commit != head:
                raise ValueError("The build receipt identifies a different source commit")
        return

    if platform.system() != "Darwin" or platform.machine() != "arm64":
        raise ValueError("Supply the cross-build receipt with --receipt or beside the executable as .build.json")
    with tempfile.TemporaryDirectory(prefix="avl-basic-version-") as directory:
        program = Path(directory) / "version.bas"
        program.write_text("10 PRINT VERSION$\n20 END\n", encoding="ascii")
        result = subprocess.run(
            [str(binary), str(program)], cwd=directory, capture_output=True, text=True,
            encoding="utf-8", timeout=30, check=True,
            env=dict(os.environ, AVL_BASIC_WINDOW="0", AVL_BASIC_AUDIO="off", AVL_BASIC_COLOR="never"),
        )
    if result.stdout.strip() != version:
        raise ValueError(f"Expected AVL BASIC {version}, got {result.stdout.strip()!r}")


def write_first_readmes(stage: Path, version: str, minimum: str) -> None:
    (stage / "README-FIRST.txt").write_text(
        f"""AVL BASIC {version} for Mac with Apple silicon

Deployment target recorded in the executable is macOS {minimum}.

Extract the archive and double-click {FINDER_LAUNCHER} in Finder.
It opens AVL BASIC in Terminal in the extracted folder.

To start it directly from Terminal, type cd followed by a space, drag the
extracted folder into Terminal and press Return. Run the following command.

    ./avl-basic

From the BASIC prompt you can run a bundled sample.

    RUN "samples/g-jelly.bas"

Keep the samples folder together with the executable so relative asset paths
resolve. The package uses macOS desktop graphics and system audio.

The executable carries an ad hoc signature and is distributed without Apple
notarization. macOS may ask you to approve the launcher and the interpreter
separately. Verify the archive against the release SHA256SUMS. For a trusted
download, choose Open Anyway in System Settings > Privacy & Security after
each blocked launch.
https://support.apple.com/en-us/102445

README.html includes the project overview and gallery. Open MANUAL.html for
English or MANUAL.es.html for Spanish. Both work offline. See LEEME.txt for
Spanish quick-start instructions. COPYING and LICENSES contain license notices.
""",
        encoding="utf-8",
    )
    (stage / "LEEME.txt").write_text(
        f"""AVL BASIC {version} para Mac con Apple silicon

La versión mínima indicada en el ejecutable es macOS {minimum}.

Descomprime el archivo y haz doble clic en {FINDER_LAUNCHER} en Finder.
AVL BASIC se abre en Terminal en la carpeta descomprimida.

Para arrancar directamente desde Terminal, escribe cd seguido de un espacio,
arrastra la carpeta descomprimida a Terminal y pulsa Intro. Ejecuta el comando.

    ./avl-basic

Desde la consola de BASIC puedes arrancar una de las muestras incluidas.

    RUN "samples/g-jelly.bas"

Mantén la carpeta samples junto al ejecutable para que funcionen las rutas
relativas de los recursos. El paquete utiliza los gráficos y el audio de macOS.

El ejecutable tiene firma ad hoc y se distribuye sin notarización de Apple.
macOS puede pedir autorización por separado para el lanzador y el intérprete.
Verifica el archivo con el SHA256SUMS de la versión. Si confías en la descarga,
después de cada intento bloqueado ve a Ajustes del Sistema > Privacidad y
seguridad > Abrir igualmente.
https://support.apple.com/es-es/102445

README.html incluye la presentación del proyecto y la galería. Abre
MANUAL.es.html para el manual en español o MANUAL.html para el inglés.
Ambos funcionan sin conexión. COPYING y LICENSES contienen los avisos de licencia.
""",
        encoding="utf-8",
    )


def apply_launcher_icon(launcher: Path, temporary: Path) -> None:
    helper = temporary / "set-file-icon"
    subprocess.run(
        ["/usr/bin/xcrun", "clang", "-fobjc-arc", "-framework", "AppKit",
         str(ROOT / "packaging" / "set_file_icon.m"), "-o", str(helper)],
        check=True,
    )
    subprocess.run([str(helper), str(launcher), str(ROOT / "assets" / "avl-basic.png")], check=True)


def icon_metadata(launcher: Path) -> tuple[bytes, bytes]:
    finder_info, resource_fork = (
        subprocess.check_output(["/usr/bin/xattr", "-px", attribute, str(launcher)])
        for attribute in ("com.apple.FinderInfo", "com.apple.ResourceFork")
    )
    return finder_info, resource_fork


def verify_archive(archive: Path, stage: Path, temporary: Path, digest: str) -> None:
    unpacked = temporary / "unpacked"
    subprocess.run(["/usr/bin/ditto", "-x", "-k", str(archive), str(unpacked)], check=True)
    extracted = unpacked / stage.name
    binary = extracted / "avl-basic"
    launcher = extracted / FINDER_LAUNCHER
    for executable in (binary, launcher):
        if not executable.is_file() or stat.S_IMODE(executable.stat().st_mode) != 0o755:
            raise ValueError(f"The ZIP does not contain executable {executable.name}")
    if file_sha256(binary) != digest:
        raise ValueError("The archived executable differs from the verified binary")
    subprocess.run(["/usr/bin/codesign", "--verify", "--strict", str(binary)], check=True)
    if launcher.read_bytes() != LAUNCHER_SCRIPT:
        raise ValueError("The archived Finder launcher differs from the generated script")
    if icon_metadata(launcher) != icon_metadata(stage / FINDER_LAUNCHER):
        raise ValueError("The archived Finder launcher lost its custom icon")
    for name in (
        "README-FIRST.txt", "LEEME.txt", "README.html", "MANUAL.html",
        "MANUAL.es.html", "COPYING", "LICENSES", "samples/g-jelly.bas",
    ):
        member = extracted / name
        if not member.is_file() or not member.stat().st_size:
            raise ValueError(f"The ZIP is missing {name}")


def build_package(binary: Path, receipt: Path | None = None) -> Path:
    if platform.system() != "Darwin":
        raise ValueError("The macOS ZIP must be built on a Mac to preserve the Finder icon")
    binary = binary.expanduser().resolve(strict=True)
    if not binary.is_file():
        raise ValueError("Expected a release executable file")
    version = language_version()
    minimum = deployment_target(binary)
    if int(minimum.split(".", 1)[0]) < MINIMUM_MACOS_VERSION:
        raise ValueError(f"Expected a deployment target of macOS {MINIMUM_MACOS_VERSION}.0 or later, found {minimum}")
    digest = file_sha256(binary)
    if receipt is None:
        adjacent_receipt = binary.with_name(binary.name + ".build.json")
        if adjacent_receipt.is_file():
            receipt = adjacent_receipt
    verify_version(binary, version, receipt, digest)
    documentation_tools()

    package_name = f"avl-basic-{version}-macos-arm64"
    archive_path = RELEASE_DIR / f"{package_name}.zip"
    RELEASE_DIR.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="avl-basic-macos-", dir=RELEASE_DIR) as directory:
        temporary = Path(directory)
        stage = temporary / package_name
        stage.mkdir()
        packaged_binary = stage / "avl-basic"
        copy_release_binary(ReleaseBinary(binary, digest), packaged_binary)
        packaged_binary.chmod(0o755)
        launcher = stage / FINDER_LAUNCHER
        launcher.write_bytes(LAUNCHER_SCRIPT)
        launcher.chmod(0o755)
        apply_launcher_icon(launcher, temporary)
        for name in ("COPYING", "LICENSES"):
            shutil.copy2(ROOT / name, stage / name)
        copy_tree(ROOT / "samples", stage / "samples")
        build_html_manuals(stage)
        build_html_readme(stage)
        write_first_readmes(stage, version, minimum)

        pending = temporary / archive_path.name
        subprocess.run(["/usr/bin/ditto", "-c", "-k", "--sequesterRsrc", "--keepParent",
                        str(stage), str(pending)], check=True)
        verify_archive(pending, stage, temporary, digest)
        pending.replace(archive_path)
    return archive_path


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", required=True, type=Path, help="Built aarch64-apple-darwin executable")
    parser.add_argument(
        "--receipt", type=Path,
        help="Cross-build JSON receipt, by default <binary>.build.json when present",
    )
    args = parser.parse_args()
    try:
        print(build_package(args.binary, args.receipt))
    except (OSError, ValueError, KeyError, subprocess.SubprocessError) as error:
        parser.exit(1, f"macOS packaging failed: {error}\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
