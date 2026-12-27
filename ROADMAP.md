# Roadmap

A milestone is done when its checks have been run on a real machine and recorded in [BENCHMARKS.md](BENCHMARKS.md).

| Milestone | Done when |
|---|---|
| M0 Foundation | Workspace builds, core tests pass, CI file present |
| M1 Voice | Streaming partials from real audio; false-interruption and WER numbers measured |
| M2 Instant commands | Real apps open, focus and close; dispatch latency measured |
| M3 Claude | Multi-step task completes through MCP; stop kills it mid-run; injection tests pass |
| M4 Desktop | Bar, overlay, tray, shortcuts and approvals work in the real app |
| M5 Memory | Memory is viewable, editable, deletable; workflows replay through the same gate |
| M6 Release | Installer built and launched; security review recorded; docs complete |

## Targets

| Measure | Target |
|---|---|
| Global shortcut | < 50 ms |
| First partial transcript | < 300 ms |
| Local intent | < 100 ms |
| Instant dispatch | < 100 ms |
| Stop after confirmed interruption | < 100 ms |
| Interruption recognised | 150 to 350 ms |
| Speech end to action | < 500 ms |
