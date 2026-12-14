#!/usr/bin/env bash
# Run from the app's Cargo workspace. Produces a static, HTTPS-hostable folder.
set -euo pipefail
usage="usage: web-build.sh PACKAGE [--example NAME] [--features LIST] [--no-default-features] [--out DIR] [--title TEXT] [--opt] [--dev] [--watch] [--no-html] [--names]"
package=${1:?$usage}
shift
example=
out=target/web
title=Rune
opt=false
dev=false
watch=false
html=true
names=false
# Cargo feature flags for the app's build, as cargo takes them: an app turns off for the web what
# a browser can't do.
features=()
while (($#)); do
    case "$1" in
        --example) example=${2:?--example needs a name}; shift 2 ;;
        --features) features+=(--features "${2:?--features needs a list}"); shift 2 ;;
        --no-default-features) features+=(--no-default-features); shift ;;
        --out) out=${2:?--out needs a directory}; shift 2 ;;
        --title) title=${2:?--title needs text}; shift 2 ;;
        --opt) opt=true; shift ;;
        --dev) dev=true; shift ;;
        --watch) watch=true; shift ;;
        --no-html) html=false; shift ;;
        --names) names=true; shift ;;
        -h|--help) echo "$usage"; exit 0 ;;
        *) echo "unknown option: $1" >&2; echo "$usage" >&2; exit 2 ;;
    esac
done
# Build with the toolchain's own cargo rather than a `cargo` wrapper on PATH, which may run
# the build on another machine and leave no wasm here. Set CARGO to choose a cargo binary.
cargo=${CARGO:-$(rustup which cargo 2>/dev/null || command -v cargo)}
# Calling the toolchain's cargo directly skips rustup's proxy, so pin the toolchain for the
# rustc it runs too: build scripts compile outside the repo, where rust-toolchain.toml can't reach.
if [[ -z ${RUSTUP_TOOLCHAIN:-} ]] && toolchain=$(rustup show active-toolchain 2>/dev/null); then
    export RUSTUP_TOOLCHAIN=${toolchain%% *}
fi
meta=$("$cargo" metadata --format-version 1 --no-deps)
selection=$(python3 -c '
import json,sys
m=json.load(sys.stdin); p=next((p for p in m["packages"] if p["name"]==sys.argv[1]),None)
if p is None: sys.exit("package is not a workspace member")
targets=[t for t in p["targets"] if "example" in t["kind"] and t["name"]==sys.argv[2]] if sys.argv[2] else [t for t in p["targets"] if "cdylib" in t["crate_types"]]
if not targets and not sys.argv[2]: targets=[t for t in p["targets"] if "bin" in t["kind"]]
if len(targets)!=1: sys.exit("select one cdylib, binary, or --example target")
t=targets[0]
print(m["workspace_root"]); print(m["target_directory"]); print(t["name"])
print("example" if sys.argv[2] else "lib" if "cdylib" in t["crate_types"] else "bin")
' "$package" "$example" <<< "$meta")
root=$(sed -n '1p' <<< "$selection")
target=$(sed -n '2p' <<< "$selection")
name=$(sed -n '3p' <<< "$selection")
kind=$(sed -n '4p' <<< "$selection")
if $dev; then
    # The debug profile without debug info, with dependencies at opt-level 1: an edit rebuilds
    # only this package, unoptimized, while Rune and the rest stay fast at run time.
    profile=web-dev
    build=(--profile web-dev --config 'profile.web-dev.inherits="dev"' --config 'profile.web-dev.debug=0'
        --config 'profile.web-dev.package."*".opt-level=1')
    # `"*"` covers only non-members, so name the workspace members this package depends on.
    while IFS= read -r member; do
        [[ -n $member ]] && build+=(--config "profile.web-dev.package.\"$member\".opt-level=1")
    done < <(python3 -c '
import json,sys
m=json.load(sys.stdin); by={p["name"]:p for p in m["packages"]}
todo=[sys.argv[1]]; seen=set()
while todo:
    for d in by[todo.pop()]["dependencies"]:
        if d.get("path") and d["name"] in by and d["name"] not in seen and d["kind"] is None:
            seen.add(d["name"]); todo.append(d["name"])
print("\n".join(sorted(seen - {sys.argv[1]})))
' "$package" <<< "$meta")
    opt=false
else
    profile=release
    build=(--release)
    # Defaults for size; set any of these to override, e.g. CARGO_PROFILE_RELEASE_LTO=fat for a smaller, slower build.
    export CARGO_PROFILE_RELEASE_OPT_LEVEL=${CARGO_PROFILE_RELEASE_OPT_LEVEL:-s} \
        CARGO_PROFILE_RELEASE_LTO=${CARGO_PROFILE_RELEASE_LTO:-thin} CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1 \
        CARGO_PROFILE_RELEASE_DEBUG=0 CARGO_PROFILE_RELEASE_STRIP=debuginfo
    # Panic messages carry source paths; keep the builder's home folder out of a wasm meant for the public.
    # rustc applies the last matching prefix, so the narrower cargo home comes after the home folder.
    export RUSTFLAGS="${RUSTFLAGS:-} --remap-path-prefix=$HOME=/home --remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=/cargo"
fi
args=(--lib)
artifact="$target/wasm32-unknown-unknown/$profile/${name//-/_}.wasm"
if [[ $kind == example ]]; then args=(--example "$name"); artifact="$target/wasm32-unknown-unknown/$profile/examples/$name.wasm"; fi
if [[ $kind == bin ]]; then args=(--bin "$name"); artifact="$target/wasm32-unknown-unknown/$profile/$name.wasm"; fi
version=$(python3 -c 'import sys,tomllib; print(next(p["version"] for p in tomllib.load(open(sys.argv[1],"rb"))["package"] if p["name"]=="wasm-bindgen"))' "$root/Cargo.lock")
if ! command -v wasm-bindgen >/dev/null || [[ $(wasm-bindgen --version) != "wasm-bindgen $version" ]]; then
    echo "Install the matching CLI: cargo install wasm-bindgen-cli --version $version --locked" >&2
    exit 2
fi
marker='<!-- generated by rune web-build.sh: delete this line to keep your own edits -->'
build_id=$(date +%s)

write_html() {
    local reload='' import="import init from './app.js?v=$build_id';" load="await init({ module_or_path: './app_bg.wasm?v=$build_id' });"
    if $watch; then
        import=
        reload='<script src="reload.js"></script>'
        load="const v = Date.now(); const { default: init } = await import('./app.js?v=' + v); await init({ module_or_path: './app_bg.wasm?v=' + v });"
    fi
    cat > "$out/index.html" <<HTML
<!doctype html>
$marker
<html lang="en">
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1,maximum-scale=1,user-scalable=no,viewport-fit=cover">
<meta name="color-scheme" content="light dark">
<title>$title</title>
<style>html,body{margin:0;width:100%;height:100%;overflow:hidden;overscroll-behavior:none;touch-action:none}#status{font:16px system-ui;padding:24px}[data-rune-web-image][data-failed]{visibility:hidden}</style>
<div id="status">Loading…</div>
$reload
<script>
// A picture that fails to load (no poster found) is hidden, so what the canvas draws
// beneath it shows instead of the browser's broken-image icon.
for (const [type, failed] of [['error', true], ['load', false]]) {
    addEventListener(type, (event) => {
        if (event.target instanceof HTMLImageElement && event.target.hasAttribute('data-rune-web-image')) {
            event.target.toggleAttribute('data-failed', failed);
        }
    }, true);
}
</script>
<script type="module">
$import
try {
    $load
    document.querySelector('#status').remove();
} catch (error) {
    document.querySelector('#status').textContent = String(error);
    console.error(error);
}
</script>
</html>
HTML
}

# Rune's default fonts embed Inter cut to Latin, Greek and Cyrillic text and fetch the full faces from beside
# app.js once the first frame is up. Locate them in the build's dep-info first (normalizing Windows backslashes
# and Make-escaped spaces); Cargo omits non-path (git/registry) crates from dep-info, so fall back to following
# the package's resolved dependencies in cargo metadata when dep-info has no match.
copy_inter_faces() {
    local dep=$1 dest=$2 cut= dir= has_dep=0 need_meta=1 full_meta= face=
    local faces=(Inter-Regular.ttf Inter-Medium.ttf Inter-SemiBold.ttf)
    if [[ -f $dep ]]; then
        has_dep=1
        cut=$(awk '
            {
                gsub(/\r$/, "")
                gsub(/\\ /, "\034")
                gsub(/\\/, "/")
                n = split($0, a, /[ \t]+/)
                for (i = 1; i <= n; i++) {
                    gsub(/\034/, " ", a[i])
                    sub(/:$/, "", a[i])
                    if (a[i] ~ /(^|\/)assets\/web\/first\/Inter-Regular\.ttf$/) {
                        print a[i]
                        exit
                    }
                }
            }
        ' "$dep") || return 1
        cut=${cut%$'\r'}
        if [[ -n $cut ]]; then
            dir=${cut%/first/Inter-Regular.ttf}
        fi
    fi
    if [[ -z $dir && $has_dep == 1 && -f "${root:-}/Cargo.lock" ]]; then
        # Dep-info already covers every path dependency. Only fall back to `cargo metadata` when
        # the lockfile contains a non-path (git/registry) `rune` crate; otherwise `cargo metadata`
        # tries to resolve unrelated workspace members whose crates were never fetched.
        need_meta=$(python3 -c '
import sys, tomllib
pkgs = tomllib.load(open(sys.argv[1], "rb")).get("package", [])
print("1" if any(p.get("name") == "rune" and p.get("source") for p in pkgs) else "0")
' "$root/Cargo.lock") || return 1
        need_meta=${need_meta%$'\r'}
    fi
    if [[ -z $dir && $need_meta == 1 ]]; then
        if ! full_meta=$("$cargo" metadata --format-version 1 --offline --filter-platform wasm32-unknown-unknown 2>/dev/null); then
            if ! full_meta=$("$cargo" metadata --format-version 1 --filter-platform wasm32-unknown-unknown); then
                echo "failed to locate Rune Inter faces: cargo metadata failed" >&2
                return 1
            fi
        fi
        dir=$(python3 -c '
import json, sys
m = json.load(sys.stdin)
pkg_name, kind, has_dep = sys.argv[1], sys.argv[2], sys.argv[3] == "1"
pkgs = {p["id"]: p for p in m["packages"]}
members = set(m.get("workspace_members", []))
root = next((p["id"] for p in m["packages"] if p["id"] in members and p["name"] == pkg_name), None)
if root is None:
    root = next((p["id"] for p in m["packages"] if p["name"] == pkg_name), None)
if root is None:
    sys.exit(f"failed to locate Rune Inter faces: package {pkg_name!r} not in cargo metadata")
resolve = m.get("resolve") or {}
nodes = {n["id"]: n for n in resolve.get("nodes", [])}
if root not in nodes:
    sys.exit(f"failed to locate Rune Inter faces: package {pkg_name!r} missing from resolve graph")
seen, todo, runes = {root}, [root], []
while todo:
    cur = todo.pop()
    node = nodes.get(cur)
    if node is None:
        continue
    if pkgs[cur]["name"] == "rune":
        runes.append((pkgs[cur], node))
    allow_dev = cur == root and kind == "example"
    for dep in node.get("deps", []):
        kinds = dep.get("dep_kinds") or [{"kind": None}]
        if not any(dk.get("kind") is None or (allow_dev and dk.get("kind") == "dev") for dk in kinds):
            continue
        pid = dep["pkg"]
        if pid not in seen and pid in pkgs:
            seen.add(pid)
            todo.append(pid)
embedded = [p for p, n in runes if "embedded-fonts" in n.get("features", []) and not (has_dep and p.get("source") is None)]
if not embedded:
    sys.exit(0)
dirs = set()
for p in embedded:
    parts = p["manifest_path"].replace("\\", "/").rsplit("/", 1)
    dirs.add((parts[0] + "/assets/web") if len(parts) == 2 else "assets/web")
if len(dirs) != 1:
    sys.exit("failed to locate Rune Inter faces: multiple rune packages with embedded-fonts found")
sys.stdout.write(next(iter(dirs)))
' "$package" "$kind" "$has_dep" <<< "$full_meta") || return 1
        dir=${dir%$'\r'}
    fi
    if [[ -n $dir ]]; then
        if [[ $dir != /* && $dir != [A-Za-z]:/* && -n ${root:-} && -d "$root/$dir" ]]; then
            dir="$root/$dir"
        fi
        for face in "${faces[@]}"; do
            if [[ ! -f "$dir/$face" ]]; then
                echo "missing Rune full Inter face: $dir/$face" >&2
                return 1
            fi
            cp "$dir/$face" "$dest/"
        done
    fi
}

# Replaces wasm-bindgen's crate-disambiguator suffix on each `snippets/<crate>-<id>/` folder
# with the 16-hex SHA-256 of its file contents and rewrites `./snippets/<old>/` imports in the
# generated JS, `.d.ts`, and `_bg.wasm` Import Section (`section id == 2`). Keeps Vite-clean
# static relative paths (no `?v=` on snippets) while ensuring a CDN never serves a stale
# snippet when JS changes under the same crate hash and keeping wasm import descriptors in sync.
content_address_snippets() {
    local bindgen_dir=$1 out_name=$2
    python3 - "$bindgen_dir" "$out_name" <<'PY'
import hashlib
import os
import pathlib
import re
import shutil
import sys

WASM_MAGIC = b"\x00asm"
WASM_VERSION = b"\x01\x00\x00\x00"
SNIPPET_SPEC_RE = re.compile(
    r"'((?:\./)?snippets/)([^/'\r\n]+)/([^'\r\n]+)'"
    r'|"((?:\./)?snippets/)([^/"\r\n]+)/([^"\r\n]+)"'
)


def _unpack_snippet_match(match: re.Match[str]) -> tuple[str, str, str, str]:
    if match.group(1) is not None:
        return "'", match.group(1), match.group(2), match.group(3)
    return '"', match.group(4), match.group(5), match.group(6)


def hash_tree(root: pathlib.Path) -> str:
    h = hashlib.sha256()
    files = sorted(
        (p for p in root.rglob("*") if p.is_file()),
        key=lambda p: p.relative_to(root).as_posix(),
    )
    for p in files:
        rel = p.relative_to(root).as_posix()
        data = p.read_bytes()
        h.update(f"{len(rel)}:{rel}\0".encode("utf-8"))
        h.update(len(data).to_bytes(8, "little"))
        h.update(data)
    return h.hexdigest()[:16]


def encode_u32_leb128(value: int) -> bytes:
    if value < 0 or value > 0xFFFFFFFF:
        raise ValueError(f"wasm u32 value out of range: {value}")
    out = bytearray()
    while True:
        byte = value & 0x7F
        value >>= 7
        if value:
            out.append(byte | 0x80)
        else:
            out.append(byte)
            return bytes(out)


def read_u32_leb128(buf: bytes, pos: int, end: int) -> tuple[int, int]:
    result = 0
    shift = 0
    for _ in range(5):
        if pos >= end:
            raise ValueError("truncated wasm u32 LEB128")
        byte = buf[pos]
        pos += 1
        if shift == 28 and (byte & 0xF0) != 0:
            raise ValueError("wasm u32 LEB128 overflow")
        result |= (byte & 0x7F) << shift
        if (byte & 0x80) == 0:
            return result, pos
        shift += 7
    raise ValueError("wasm u32 LEB128 overflow")


def skip_u64_leb128(buf: bytes, pos: int, end: int) -> int:
    shift = 0
    for _ in range(10):
        if pos >= end:
            raise ValueError("truncated wasm u64 LEB128")
        byte = buf[pos]
        pos += 1
        if shift == 63 and (byte & 0xFE) != 0:
            raise ValueError("wasm u64 LEB128 overflow")
        if (byte & 0x80) == 0:
            return pos
        shift += 7
    raise ValueError("wasm u64 LEB128 overflow")


def skip_s33_leb128(buf: bytes, pos: int, end: int) -> int:
    shift = 0
    for _ in range(5):
        if pos >= end:
            raise ValueError("truncated wasm s33 LEB128")
        byte = buf[pos]
        pos += 1
        if shift == 28:
            if (byte & 0x80) != 0:
                raise ValueError("wasm s33 LEB128 overflow")
            expected_hi = 0x60 if (byte & 0x10) != 0 else 0x00
            if (byte & 0x60) != expected_hi:
                raise ValueError("wasm s33 LEB128 overflow")
            return pos
        if (byte & 0x80) == 0:
            return pos
        shift += 7
    raise ValueError("wasm s33 LEB128 overflow")


def skip_ref_type(buf: bytes, pos: int, end: int) -> int:
    if pos >= end:
        raise ValueError("truncated wasm reference type")
    byte = buf[pos]
    pos += 1
    if 0x69 <= byte <= 0x74:
        return pos
    if byte in (0x63, 0x64):
        return skip_s33_leb128(buf, pos, end)
    raise ValueError(f"unsupported wasm reference type: 0x{byte:02x}")


def skip_val_type(buf: bytes, pos: int, end: int) -> int:
    if pos >= end:
        raise ValueError("truncated wasm value type")
    byte = buf[pos]
    if 0x7B <= byte <= 0x7F:
        return pos + 1
    return skip_ref_type(buf, pos, end)


def skip_limits(buf: bytes, pos: int, end: int, *, is_memory: bool) -> int:
    if pos >= end:
        raise ValueError("truncated wasm limits")
    flags = buf[pos]
    pos += 1
    allowed_mask = 0x0F if is_memory else 0x05
    if flags & ~allowed_mask:
        kind_label = "memory" if is_memory else "table"
        raise ValueError(f"unsupported wasm {kind_label} limits flags: 0x{flags:02x}")
    has_max = bool(flags & 0x01)
    is_shared = bool(flags & 0x02)
    is_64 = bool(flags & 0x04)
    has_page_size = bool(flags & 0x08)
    if is_shared and not has_max:
        raise ValueError("invalid wasm shared limits without maximum")
    pos = skip_u64_leb128(buf, pos, end) if is_64 else read_u32_leb128(buf, pos, end)[1]
    if has_max:
        pos = skip_u64_leb128(buf, pos, end) if is_64 else read_u32_leb128(buf, pos, end)[1]
    if has_page_size:
        page_size_log2, pos = read_u32_leb128(buf, pos, end)
        if page_size_log2 not in (0, 16):
            raise ValueError(f"unsupported wasm memory page size exponent: {page_size_log2}")
    return pos


def skip_import_desc(buf: bytes, pos: int, end: int) -> int:
    if pos >= end:
        raise ValueError("truncated wasm import descriptor")
    kind = buf[pos]
    pos += 1
    if kind == 0x00:
        _, pos = read_u32_leb128(buf, pos, end)
        return pos
    if kind == 0x01:
        pos = skip_ref_type(buf, pos, end)
        return skip_limits(buf, pos, end, is_memory=False)
    if kind == 0x02:
        return skip_limits(buf, pos, end, is_memory=True)
    if kind == 0x03:
        pos = skip_val_type(buf, pos, end)
        if pos >= end:
            raise ValueError("truncated wasm global mutability")
        mut = buf[pos]
        if mut not in (0x00, 0x01):
            raise ValueError(f"invalid wasm global mutability: 0x{mut:02x}")
        return pos + 1
    if kind == 0x04:
        if pos >= end:
            raise ValueError("truncated wasm tag attribute")
        attr = buf[pos]
        if attr != 0x00:
            raise ValueError(f"unsupported wasm tag attribute: 0x{attr:02x}")
        _, pos = read_u32_leb128(buf, pos + 1, end)
        return pos
    raise ValueError(f"unsupported wasm import kind: 0x{kind:02x}")


def resolve_snippet_file(snippets_dir: pathlib.Path, folder: str, rel_path: str) -> pathlib.Path:
    if not folder or folder in (".", "..") or "/" in folder or "\\" in folder:
        raise ValueError(f"invalid snippet folder name: {folder!r}")
    parts = pathlib.PurePosixPath(rel_path).parts
    if not parts or rel_path.startswith("/") or "\\" in rel_path or any(p in ("", ".", "..") for p in parts):
        raise ValueError(f"invalid snippet relative path: {rel_path!r}")
    target = (snippets_dir / folder).joinpath(*parts)
    if not target.is_file():
        raise ValueError(f"missing snippet file: snippets/{folder}/{rel_path}")
    return target


def rewrite_wasm_snippet_imports(
    buf: bytes,
    renames: dict[str, str],
    valid_dirs: set[str] | None = None,
    snippets_dir: pathlib.Path | None = None,
) -> tuple[bytes, bool]:
    if len(buf) < 8 or buf[:4] != WASM_MAGIC:
        raise ValueError("invalid wasm module: bad magic header")
    if buf[4:8] != WASM_VERSION:
        raise ValueError("invalid wasm module: unsupported version")

    out = bytearray(buf[:8])
    pos = 8
    total = len(buf)
    seen_import_section = False
    changed = False

    while pos < total:
        section_start = pos
        sid = buf[pos]
        if sid > 13:
            raise ValueError(f"unsupported wasm section id: {sid}")
        pos += 1
        section_size, payload_start = read_u32_leb128(buf, pos, total)
        payload_end = payload_start + section_size
        if payload_end > total:
            raise ValueError(f"truncated wasm section {sid}")

        if sid != 2:
            out.extend(buf[section_start:payload_end])
            pos = payload_end
            continue

        if seen_import_section:
            raise ValueError("duplicate wasm import section")
        seen_import_section = True

        import_count, q = read_u32_leb128(buf, payload_start, payload_end)
        new_payload = bytearray(encode_u32_leb128(import_count))
        section_changed = False

        for _ in range(import_count):
            mod_len, q = read_u32_leb128(buf, q, payload_end)
            mod_end = q + mod_len
            if mod_end > payload_end:
                raise ValueError("truncated wasm import module name")
            try:
                mod_name = buf[q:mod_end].decode("utf-8")
            except UnicodeDecodeError as exc:
                raise ValueError("invalid UTF-8 in wasm import module name") from exc
            q = mod_end

            field_len_start = q
            field_len, q = read_u32_leb128(buf, q, payload_end)
            field_end = q + field_len
            if field_end > payload_end:
                raise ValueError("truncated wasm import field name")
            try:
                buf[q:field_end].decode("utf-8")
            except UnicodeDecodeError as exc:
                raise ValueError("invalid UTF-8 in wasm import field name") from exc
            q = field_end

            q = skip_import_desc(buf, q, payload_end)
            rest_bytes = buf[field_len_start:q]

            new_mod_name = mod_name
            if mod_name.startswith("./snippets/") or mod_name.startswith("snippets/"):
                prefix_slash = "./snippets/" if mod_name.startswith("./snippets/") else "snippets/"
                tail = mod_name[len(prefix_slash):]
                if "/" not in tail:
                    raise ValueError(f"malformed wasm snippet import module: {mod_name!r}")
                folder, rel = tail.split("/", 1)
                if not folder or not rel:
                    raise ValueError(f"malformed wasm snippet import module: {mod_name!r}")
                new_folder = renames.get(folder, folder)
                if valid_dirs is not None and new_folder not in valid_dirs:
                    raise ValueError(f"unresolved wasm snippet import module: {mod_name!r} -> {new_folder!r}")
                if snippets_dir is not None:
                    resolve_snippet_file(snippets_dir, new_folder, rel)
                if new_folder != folder:
                    new_mod_name = f"{prefix_slash}{new_folder}/{rel}"
                    section_changed = True

            new_mod_raw = new_mod_name.encode("utf-8")
            new_payload.extend(encode_u32_leb128(len(new_mod_raw)))
            new_payload.extend(new_mod_raw)
            new_payload.extend(rest_bytes)

        if q != payload_end:
            raise ValueError("trailing bytes in wasm import section")

        if section_changed:
            out.append(2)
            out.extend(encode_u32_leb128(len(new_payload)))
            out.extend(new_payload)
            changed = True
        else:
            out.extend(buf[section_start:payload_end])

        pos = payload_end

    return (bytes(out) if changed else buf), changed


def content_address_snippets_dir(bindgen_dir: pathlib.Path, out_name: str) -> dict[str, str]:
    snippets_dir = bindgen_dir / "snippets"
    if snippets_dir.is_symlink():
        raise ValueError(
            f"refusing symlink in wasm-bindgen snippets: {snippets_dir.relative_to(bindgen_dir).as_posix()}"
        )
    if snippets_dir.exists() and not snippets_dir.is_dir():
        raise ValueError(
            f"wasm-bindgen snippets path is not a directory: {snippets_dir.relative_to(bindgen_dir).as_posix()}"
        )

    renames: dict[str, str] = {}
    valid_dirs: set[str] = set()

    if snippets_dir.is_dir():
        for dirpath, dirnames, filenames in os.walk(snippets_dir, followlinks=False):
            for name in sorted(dirnames) + sorted(filenames):
                p = pathlib.Path(dirpath) / name
                if p.is_symlink():
                    raise ValueError(
                        f"refusing symlink in wasm-bindgen snippets: {p.relative_to(bindgen_dir).as_posix()}"
                    )

        staged: list[tuple[pathlib.Path, str, str]] = []
        entries = sorted(
            (d for d in snippets_dir.iterdir() if d.is_dir()),
            key=lambda d: d.name,
        )
        stage_idx = 0
        for d in entries:
            digest = hash_tree(d)
            prefix = re.sub(r"-[0-9a-f]{16}$", "", d.name)
            new_name = f"{prefix}-{digest}"
            if new_name == d.name:
                continue
            while True:
                stage_path = snippets_dir / f".stage-{stage_idx}"
                stage_idx += 1
                if not stage_path.exists() and not stage_path.is_symlink():
                    break
            d.rename(stage_path)
            staged.append((stage_path, d.name, new_name))
            renames[d.name] = new_name

        for stage_path, _old_name, new_name in staged:
            target = snippets_dir / new_name
            if target.exists():
                shutil.rmtree(stage_path)
            else:
                stage_path.rename(target)

        valid_dirs = {d.name for d in snippets_dir.iterdir() if d.is_dir()}

    def _replace_snippet(match: re.Match[str]) -> str:
        quote, prefix, folder, rel = _unpack_snippet_match(match)
        return f"{quote}{prefix}{renames.get(folder, folder)}/{rel}{quote}"

    for fname in (f"{out_name}.js", f"{out_name}.d.ts"):
        fpath = bindgen_dir / fname
        if not fpath.is_file():
            continue
        text = fpath.read_text(encoding="utf-8")
        updated = SNIPPET_SPEC_RE.sub(_replace_snippet, text) if renames else text
        for m in SNIPPET_SPEC_RE.finditer(updated):
            _quote, prefix, folder, rel = _unpack_snippet_match(m)
            if folder not in valid_dirs:
                raise ValueError(f"unresolved snippet import {prefix}{folder}/{rel!r} in {fname}")
            resolve_snippet_file(snippets_dir, folder, rel)
        if updated != text:
            fpath.write_text(updated, encoding="utf-8", newline="\n")

    wasm_path = bindgen_dir / f"{out_name}_bg.wasm"
    if not wasm_path.is_file():
        raise ValueError(f"missing wasm binary beside snippets: {wasm_path.name}")
    wasm_bytes = wasm_path.read_bytes()
    updated_wasm, wasm_changed = rewrite_wasm_snippet_imports(
        wasm_bytes,
        renames,
        valid_dirs=valid_dirs,
        snippets_dir=snippets_dir if snippets_dir.is_dir() else None,
    )
    if wasm_changed:
        wasm_path.write_bytes(updated_wasm)

    return renames


def main(argv: list[str]) -> int:
    if len(argv) != 3:
        sys.stderr.write("usage: content_address_snippets <bindgen_dir> <out_name>\n")
        return 2
    try:
        content_address_snippets_dir(pathlib.Path(argv[1]), argv[2])
    except ValueError as exc:
        sys.stderr.write(f"{exc}\n")
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
PY
}

build_once() {
    local start=$SECONDS
    "$cargo" build -p "$package" --target wasm32-unknown-unknown "${build[@]}" ${features[@]+"${features[@]}"} "${args[@]}" || return 1
    if [[ ! -f $artifact ]]; then
        echo "cargo finished but $artifact is missing. If cargo ran on another machine, set CARGO to a local cargo binary." >&2
        return 1
    fi
    # Build into a staging folder beside the output, then rename each file into place, so a
    # page loading mid-build never gets app.js and app_bg.wasm from different builds.
    local next="$out/.next"
    rm -rf "$next"
    mkdir -p "$next"
    # A release build drops the function-name section (over 40% of an unoptimized wasm); a `--dev`
    # build, or `--names` for profiling, keeps it so panics and profiles name their functions.
    local bindgen=(--target web --out-dir "$next" --out-name app)
    $dev || $names || bindgen+=(--remove-name-section)
    wasm-bindgen "${bindgen[@]}" "$artifact" || return 1
    content_address_snippets "$next" app || return 1
    if $opt; then
        local keep=()
        $names && keep=(-g)
        wasm-opt -Oz ${keep[@]+"${keep[@]}"} --enable-bulk-memory --enable-nontrapping-float-to-int --enable-sign-ext --enable-reference-types \
            "$next/app_bg.wasm" -o "$next/app_bg.opt.wasm" || return 1
        mv "$next/app_bg.opt.wasm" "$next/app_bg.wasm"
    fi
    copy_inter_faces "${artifact%.wasm}.d" "$next" || return 1
    local entry
    for entry in "$next"/*; do
        if [[ -d $entry ]]; then
            rm -rf "${out:?}/$(basename "$entry")"
        fi
        mv -f "$entry" "$out/"
    done
    rmdir "$next"
    if $html; then
        if [[ ! -e $out/index.html ]] || grep -qF "$marker" "$out/index.html"; then
            write_html
        else
            echo "Kept $out/index.html: it has no generated-by marker."
        fi
    fi
    if $watch; then
        cat > "$out/reload.js" <<'JS'
// Reloads the page when web-build.sh --watch finishes a build.
(() => {
    const url = new URL('.stamp', document.currentScript?.src ?? location.href);
    let last;
    const timer = setInterval(async () => {
        try {
            const stamp = await (await fetch(url, { cache: 'no-store' })).text();
            if (last !== undefined && stamp !== last) {
                clearInterval(timer);
                try { window.__runeDevSave?.(); } catch {}
                location.reload();
                return;
            }
            last = stamp;
        } catch {}
    }, 500);
})();
JS
        echo "$(date +%s)-$RANDOM" > "$out/.stamp"
    else
        rm -f "$out/reload.js" "$out/.stamp"
    fi
    $dev || python3 -c 'import gzip,pathlib,sys; p=pathlib.Path(sys.argv[1]); b=p.read_bytes(); print(f"{p}: {len(b):,} bytes raw, {len(gzip.compress(b,mtime=0)):,} bytes gzip")' "$out/app_bg.wasm"
    echo "Built $profile in $((SECONDS - start)) s. Static folder: $out"
}

if ! $watch; then
    build_once
    exit
fi
echo "Watching. Serve the folder with: python3 -m http.server 8000 -d $out (then open http://localhost:8000)"
# Poll the workspace members' files, skipping build output, and return once one changed after
# the build started (so an edit made during a build is not lost) or one appeared or went away.
wait_for_change() {
    META=$meta python3 - "$out" "$1" <<'PY'
import json, os, sys, time
out, since = os.path.realpath(sys.argv[1]), float(sys.argv[2])
m = json.loads(os.environ["META"])
root = m["workspace_root"]
dirs = {os.path.dirname(p["manifest_path"]) for p in m["packages"]}
def scan():
    seen = {}
    paths = [os.path.join(root, "Cargo.toml"), os.path.join(root, "Cargo.lock")]
    for top in dirs:
        for here, subdirs, files in os.walk(top):
            subdirs[:] = [d for d in subdirs if d not in ("target", "node_modules") and not d.startswith(".")
                          and os.path.realpath(os.path.join(here, d)) != out]
            paths += [os.path.join(here, f) for f in files]
    for path in paths:
        try: seen[path] = os.stat(path).st_mtime
        except OSError: pass
    return seen
first = scan()
while True:
    now = scan()
    if now.keys() != first.keys() or max(now.values(), default=0) >= since: break
    time.sleep(0.3)
PY
}
while true; do
    started=$(python3 -c 'import time; print(time.time())')
    build_once || echo "Build failed; waiting for the next change." >&2
    wait_for_change "$started"
done
