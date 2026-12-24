cpal 0.16.0 (Apache-2.0), with two changes in `src/host/coreaudio/macos` and one for phones. cpal 0.18 has both; remove this copy when
rodio is updated.

- `data_size`, which macOS writes to, is `mut` and passed as `&mut`. Without it, an optimised build takes the size for
  zero and crashes when it lists the audio devices.
- Listing devices creates no audio units. A unit on a device that can also record makes macOS ask for the microphone,
  and the program waits for the answer. `verify_microphone.mjs` checks this on a Mac.
- `rest_outputs` for Android and iOS pauses the output streams while nothing is heard. A stream that plays silence keeps a
  phone awake.
