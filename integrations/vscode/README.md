# Mika · Local editor

Pair a **single active local file** with an open project copy in Mika. Choose the file in the Code page and use the plug button to get a one-time code. In the selected VS Code window run **Mika: Connect active editor** from the Command Palette. Enter the code in the masked prompt. The status bar plug disconnects immediately.

The extension reads the current buffer, selection, version and diagnostics only for that file. While paired, a local debugger started in the selected workspace may supply the current paused line. The extension matches the active thread, frame, source path and document version. It sends no debugger command, code or variable request. Edits are unavailable at that pause. Line reveal scrolls the same editor. Test names found in source are hints. A verified, explicitly selected change can replace one selection in one undo step. The extension never saves a file. A dirty document, auto-save or an untrusted workspace prevents edits.

Use only a code shown by your local copy of Mika. The desktop extension supports local files in a trusted folder. Changing tab, switching workspace, stopping the task or closing the project ends access. No shell command, executable, remote URL or workspace setting can supply a pairing code.

## Building for local testing

Use Node.js 24 and npm. Run the following in this directory.

```sh
npm ci --ignore-scripts
npm test
npm run package
```

In the Extensions view select **Install from VSIX** and choose `mika-local.vsix`. To run the isolated editor tests, set `VSCODE_PATH` to the absolute path of your VS Code desktop executable and run `npm run test:host`. The two disposable profiles exercise Restricted Mode and a test-only trusted folder. No existing workspace is opened by the test.


To exercise the passive location with a real Node debug session, set `VSCODE_PATH` as above and run `node host.cjs --debug`. This opt-in test starts and steps a synthetic JavaScript fixture in a temporary profile. Only the test harness can request that step. It is excluded from the VSIX. The [debug API](https://code.visualstudio.com/api/references/vscode-api#debug) supplies the active session and frame. [Debug Adapter Protocol](https://microsoft.github.io/debug-adapter-protocol/specification) events are scoped to that frame and never used as evidence that a build or test passed.
