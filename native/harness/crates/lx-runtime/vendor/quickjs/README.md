QuickJS-ng 0.18.0, unchanged amalgamated sources from
https://github.com/quickjs-ng/quickjs/releases/tag/v0.18.0 (`quickjs-amalgam.zip`,
sha256 6c05066a6b62b483e2ba0f83d7a16688c6958182b214bfd693529434cef84a9e). MIT, see LICENSE.
`shim.c` is ours: the few calls `src/lx_source/engine.rs` needs. The standard library of QuickJS
(files, processes, workers) is not compiled in.
