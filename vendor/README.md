# vendor/miniquad

miniquad 0.4.11 (MIT/Apache-2.0, see LICENSE-*) with a small Android patch for BuildAStrat:
when Android re-creates the activity in the same process (launcher relaunch after an update,
theme change…), the new activity re-attaches to the running game instead of starting a second
`main()` (which aborts in macroquad). Events from the stale activity/surface are ignored.

Changes: `java/MainActivity.java` (`MainActivity.current`, `QuadSurface.stale()`),
`src/native/android.rs` (`activityOnCreate` starts the game once per process).
