# Third-party notices / 第三方组件声明

GenomeDock itself is licensed under the **GNU Affero General Public License v3.0 only** (see `LICENSE`).
Copyright (C) 2026 Viper-Boss and GenomeDock contributors.

The installers and packages bundle the following independent programs. They are
separate executables that GenomeDock runs as child processes ("mere aggregation");
each keeps its own license. Their license texts are shipped in
`engines/licenses/` (fnOS / Docker) or `resources/engines/licenses/` (Windows).

| Component | Version | License | Source |
|---|---|---|---|
| BCFtools | 1.24 | MIT/Expat | https://github.com/samtools/bcftools |
| Minimap2 | 2.31 | MIT | https://github.com/lh3/minimap2 |
| Samtools | 1.24 | MIT/Expat | https://github.com/samtools/samtools |
| HTSlib (bgzip, tabix, linked into samtools and bcftools) | 1.24 | MIT/Expat + modified 3-clause BSD | https://github.com/samtools/htslib |
| aria2 (Windows build) | 1.37.0 | GPL-2.0-or-later with OpenSSL exception | https://github.com/aria2/aria2 |
| aria2 static Linux build | 1.37.0 | GPL-2.0-or-later (build scripts: https://github.com/abcfy2/aria2-static-build) | https://github.com/aria2/aria2 |
| zlib, bzip2, xz/liblzma, libdeflate (statically linked into samtools and bcftools) | distro versions | zlib / bzip2 / 0BSD & public domain / MIT | respective upstreams |

**aria2 source offer (GPL-2.0 §3):** the unmodified source code of aria2 1.37.0 is available at
https://github.com/aria2/aria2/releases/tag/release-1.37.0 . GenomeDock does not modify aria2.

Libraries compiled into GenomeDock itself (Rust crates and npm packages, e.g. Tauri, Axum,
Tokio, rusqlite/SQLite, Vue, vue-i18n, Pinia, lucide icons, qrcode-generator) are under permissive licenses
(MIT, Apache-2.0, ISC, BSD, Unlicense, public domain) compatible with the AGPL. Run
`cargo about` / `pnpm licenses list` for the complete list of a given build.

Reference genome data downloaded by the app is provided by NCBI, EMBL-EBI / 1000 Genomes
Project and UCSC under their own terms; see the resource cards in the app and
`crates/genome-download/resources/manifest.json`.

### GLib Rust bindings (Linux desktop)

glib 0.18.5 by the gtk-rs project contributors is included under the MIT license.
See [COPYRIGHT](vendor/glib-0.18.5/COPYRIGHT), [LICENSE](vendor/glib-0.18.5/LICENSE)
and the [upstream security backport](docs/SECURITY.md#linux-桌面依赖).
