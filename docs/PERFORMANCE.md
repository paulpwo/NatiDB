# Performance

NatiDB treats speed and memory as product requirements. This page records what was measured, what was optimized and how to reproduce it.

## Measured (Mac M2 Pro, release build, physical footprint)

| | NatiDB | DBeaver 26.2.2 |
|---|---|---|
| Idle memory | ~119 MB (Rust 33 + WebKit 86) | 414 MB |
| On disk | 11.7 MB binary | 200 MB app |
| Time to main window | ~0.4 s | 2.2-2.6 s cold |

First page of a 150k-row JOIN: 143 ms. First page of a table: 3 ms. Core paging memory stays flat at about 10 MB, even over a million rows.

The system webview is the main fixed cost (the WebKit share). On Windows, WebView2 uses more memory than WebKit does on macOS.

## Optimizations

- **Code splitting.** The first-paint bundle is the shell only. CodeMirror (SQL editor), the Redis view, the connection dialog, the history panel and the command palette load on first use through dynamic `import()`. The dialog and palette chunks are also warmed two seconds after startup so they open instantly.
  - Main chunk: 641.21 kB (209.29 kB gzip) before, 194.14 kB (64.86 kB gzip) after.
  - Lazy chunks: SqlEditor 408.43 kB (133.50 kB gzip), RedisView 16.15 kB, ConnectionDialog 13.28 kB, CommandPalette 7.61 kB, HistoryPanel 4.97 kB.
  - The total is about the same; what changed is how much JavaScript must be parsed before the window is usable.
- **Fonts.** Only the latin and latin-ext subsets of Inter Variable and JetBrains Mono Variable are bundled (declared in `src/app.css`); cyrillic, greek and vietnamese files are no longer shipped.
- **Hidden tabs.** SQL tabs and table tabs stay mounted while hidden so undo history, scroll position and loaded pages survive; they run no timers and their resize observers stay idle on `display: none` elements. Redis tabs are unmounted while hidden because their key list listens to window resize.
- **Async runtime.** Tauri's default runtime starts one worker per core. `src-tauri/src/lib.rs` builds a multi-thread tokio runtime with 2 workers (thread names `natidb-worker`) and at most 16 blocking threads, and hands it to Tauri with `tauri::async_runtime::set`. Keychain and file work still goes through `spawn_blocking`.

## Release profile

Both profiles were built with `pnpm tauri build --no-bundle` and timed with the release-mode integration tests `t3_pages_over_100k_rows` and `t3_paging_a_million_rows_keeps_memory_flat` (`NATIDB_IT=1 cargo test --release -p natidb-core --test t3_sql`), three runs each:

| Profile | Binary | Clean-ish build | Test pair wall time |
|---|---|---|---|
| `opt-level = "s"`, thin LTO | 12,596,976 bytes | 114 s | 0.55, 0.55, 0.59 s |
| `opt-level = 3`, fat LTO | 12,529,904 bytes | 186 s | 0.51, 0.51, 0.54 s |

Opt-level 3 with fat LTO is not larger here (the binary is dominated by the system-independent runtime and embedded UI, and fat LTO removes more dead code) and about 7% faster on the paging tests, which include database time. It costs about 70 s more per release build. The workspace uses `opt-level = 3` and `lto = "fat"`.

## Reproducing

```sh
pnpm tauri build --no-bundle
scripts/measure.sh target/release/natidb
```

`scripts/measure.sh` launches the release binary, polls for its first window, waits (8 s by default) and prints the physical footprint (`footprint <pid>`) of the app plus the `com.apple.WebKit` processes spawned after it started, and the time to the first window. It needs a display; reading the window count needs Accessibility permission for the terminal, otherwise the time prints `n/a`. Quit other WebKit-based apps first so only this app's processes are counted as new.
