# heffatron2000

- Do not write frontend tests. Nothing under `margin/src` gets unit, component or snapshot tests, and vitest is deliberately not installed. Verify frontend changes by typechecking (`pnpm --dir margin check`), building, and looking at the running UI.
- Backend behaviour is tested in Rust under `margin/src-tauri/tests`.
