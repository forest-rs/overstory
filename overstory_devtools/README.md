# overstory_devtools

Snapshot adapters and model helpers for Overstory inspectors.

This crate deliberately stays between the target UI and any eventual devtools
frontend. It captures owned inspection snapshots, builds cheap lookup helpers,
and projects the retained element tree into outline rows. It does not borrow or
mutate the target `Ui`.

Overstory owns domain snapshots and the same-process inspection messages.
Footfall owns time-series telemetry, snapshot envelopes, and capture files.
Remote inspection needs its own future protocol.

## Migrating from Spoor

- Replace `spoor-session` with `live-inspection`. This feature has no telemetry
  dependency and keeps the in-process client, mirror, and subscriptions.
- Replace `spoor-snapshot-session` with `footfall-snapshot`; enable
  `live-inspection` separately when needed. Footfall 0.2.0 uses `alloc` here.
- Import `InspectionRequestId`, `InspectionStreamId`, `InspectionMethod`,
  `InspectionError`, and `InspectionErrorCode` from `overstory_devtools` rather
  than Spoor's `Session*` types. `LiveInspection*` messages are now concrete
  Overstory types, and response results use Rust's `Result`.
- Replace `replace_spoor_envelopes` with `replace_footfall_envelopes` and handle
  its assembly error. It accepts one complete publication and preserves the
  attached snapshot on error. `footfall_snapshot()` returns a validated
  `footfall_session::OwnedSnapshot`; read counts, metadata, and drops from it
  instead of `DevtoolsSpoorSummary` or the raw envelope getters.
