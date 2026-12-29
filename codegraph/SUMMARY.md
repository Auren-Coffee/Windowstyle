# Windowstyle Code Graph

Generated locally on 2026-12-29 05:20 UTC for `Auren-Coffee/Windowstyle`.

> This repository includes a ready-to-use `spannercg.json` for [SpannerCG](https://github.com/cloudspannerecosystem/spannercg) plus this offline static graph (`codegraph/graph.json`) so you or an AI coding agent can immediately inspect dependencies, symbols, and blast radius without a live Google Cloud Spanner instance.

## Snapshot

- **Workspace crates:** 12 (+ 1 vendored: `eframe`)
- **Files indexed:** 112 (77 first-party, 35 vendored)
- **Rust lines:** 36,559 first-party / 48,626 total
- **Symbols extracted:** 1,748 first-party / 2,262 total
- **Graph edges:** 5,861 (3,363 call edges)

## Crate Dependency Graph

```mermaid
graph TD
    eframe["eframe (vendored)"]
    egui_explorer["egui_explorer"]
    fm_app["fm_app"]
    fm_behav["fm_behav"]
    fm_lifecycle["fm_lifecycle"]
    fm_mime["fm_mime"]
    fm_notify["fm_notify"]
    fm_persist["fm_persist"]
    fm_settings["fm_settings"]
    fm_thumbs["fm_thumbs"]
    fm_tiers["fm_tiers"]
    fm_trash["fm_trash"]
    fm_walk["fm_walk"]
    egui_explorer --> eframe
    egui_explorer --> fm_thumbs
    fm_app --> eframe
    fm_app --> egui_explorer
    fm_app --> fm_behav
    fm_app --> fm_lifecycle
    fm_app --> fm_mime
    fm_app --> fm_notify
    fm_app --> fm_persist
    fm_app --> fm_settings
    fm_app --> fm_thumbs
    fm_app --> fm_tiers
    fm_app --> fm_trash
    fm_behav --> fm_tiers
    fm_thumbs --> fm_persist
```

## Crates Overview

| Crate | Path | Files | Rust Lines | Symbols | Workspace Dependencies |
| --- | --- | ---: | ---: | ---: | --- |
| `egui_explorer` | `egui_explorer` | 13 | 14,794 | 586 | eframe, fm_thumbs |
| `fm_app` | `fm_app` | 7 | 9,671 | 366 | eframe, egui_explorer, fm_behav, fm_lifecycle, fm_mime, fm_notify, fm_persist, fm_settings, fm_thumbs, fm_tiers, fm_trash |
| `fm_behav` | `fm_crates/fm_behav` | 4 | 1,384 | 109 | fm_tiers |
| `fm_lifecycle` | `fm_crates/fm_lifecycle` | 4 | 601 | 35 | — |
| `fm_mime` | `fm_crates/fm_mime` | 2 | 296 | 14 | — |
| `fm_notify` | `fm_crates/fm_notify` | 9 | 1,242 | 53 | — |
| `fm_persist` | `fm_crates/fm_persist` | 2 | 556 | 43 | — |
| `fm_settings` | `fm_crates/fm_settings` | 2 | 1,032 | 78 | — |
| `fm_thumbs` | `fm_crates/fm_thumbs` | 2 | 2,046 | 139 | fm_persist |
| `fm_tiers` | `fm_crates/fm_tiers` | 6 | 2,162 | 151 | — |
| `fm_trash` | `fm_crates/fm_trash` | 11 | 1,938 | 105 | — |
| `fm_walk` | `fm_crates/fm_walk` | 2 | 837 | 59 | — |
| `eframe` | `vendor/eframe` | 35 | 12,067 | 514 | — |

## Vendored Patch Markers (`WINDOWSTYLE PATCH`)

- `Cargo.toml:32` — `# marked "WINDOWSTYLE PATCH". Remove once upstream exposes an opt-in for this.`
- `vendor/eframe/src/native/run.rs:278` — `// WINDOWSTYLE PATCH: a compositor that withholds frame callbacks (Hyprland, for`

## Most-Called First-Party Symbols (Blast Radius Hotspots)

| Symbol | Location | Callers |
| --- | --- | ---: |
| `AtomicFile::path` | `fm_crates/fm_persist/src/lib.rs:188` | 94 |
| `take` | `fm_crates/fm_thumbs/src/lib.rs:1601` | 80 |
| `Entry::is_dir` | `egui_explorer/src/model.rs:111` | 67 |
| `TrashItem::file_name` | `fm_crates/fm_trash/src/item.rs:29` | 59 |
| `dark_mode` | `egui_explorer/src/theme.rs:358` | 54 |
| `Scan::lock` | `egui_explorer/src/props.rs:117` | 38 |
| `Walk::next` | `fm_crates/fm_walk/src/lib.rs:105` | 30 |
| `Behavior::top` | `fm_crates/fm_behav/src/lib.rs:427` | 27 |
| `Thumbnail::size` | `fm_crates/fm_thumbs/src/lib.rs:28` | 25 |
| `Icon::paint` | `egui_explorer/src/icons.rs:367` | 25 |
| `Behavior::fold` | `fm_crates/fm_behav/src/lib.rs:243` | 24 |
| `font` | `egui_explorer/src/theme.rs:459` | 23 |
| `NamePattern::first` | `egui_explorer/src/model.rs:744` | 22 |
| `fixture` | `fm_crates/fm_tiers/src/lib.rs:577` | 21 |
| `Cv::frame` | `egui_explorer/src/icons.rs:798` | 19 |

## Largest Orchestrator Functions (Most Outgoing Calls)

| Symbol | Location | Callees |
| --- | --- | ---: |
| `AppCore::command` | `fm_app/src/main.rs:3444` | 50 |
| `AppCore::new` | `fm_app/src/main.rs:869` | 37 |
| `draw_content` | `egui_explorer/src/file_list.rs:966` | 34 |
| `info_windows` | `egui_explorer/src/shell.rs:1148` | 26 |
| `Explorer::show` | `egui_explorer/src/shell.rs:79` | 25 |
| `address_bar` | `egui_explorer/src/shell.rs:1591` | 25 |
| `AppCore::open_with_dialog_ui` | `fm_app/src/main.rs:1819` | 25 |
| `Ribbon::show_tab_strip` | `egui_explorer/src/ribbon.rs:848` | 24 |
| `paint_item` | `egui_explorer/src/file_list.rs:1634` | 23 |
| `AppCore::handle` | `fm_app/src/main.rs:3093` | 23 |
| `draw` | `egui_explorer/src/icons.rs:964` | 21 |
| `AppCore::navigate` | `fm_app/src/main.rs:1370` | 17 |
| `draw_small` | `egui_explorer/src/ribbon.rs:1530` | 16 |
| `AppCore::ui_root` | `fm_app/src/main.rs:4793` | 16 |

## Querying the Graph

Run the bundled zero-dependency query script from the repository root:

```bash
python3 codegraph/query.py summary
python3 codegraph/query.py deps fm_app
python3 codegraph/query.py find <symbol_name>
python3 codegraph/query.py callers <symbol_name>
python3 codegraph/query.py blast <symbol_or_file_substring>
```

## Connecting to SpannerCG Later

SpannerCG itself stores its graph database inside Google Cloud Spanner (or local Spanner Omni via Docker), while committing only `spannercg.json` to your Git repo. On a machine with Node.js >= 22.16:

```bash
npm i -g @google-cloud/spannercg
spannercg setup           # or: spannercg setup --backend omni
spannercg census          # verifies excludes in spannercg.json
spannercg index           # optionally pass --scip <rust-analyzer.scip>
```
