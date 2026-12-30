# Mika editor protocol 1

This protocol links one local desktop editor and the selected numbered file in an existing review. The user starts both sides manually. Permissions, socket, pairing code, editor text, diagnostics and proposed edits are in memory for one task. The Code page can only request a numbered file and a typed action. It cannot send a path, command, editor contents, candidate or debugger expression.

## Pairing and framing

1. Mika binds an ephemeral IPv4 TCP port **only** on `127.0.0.1`. A one-use invitation contains the decimal port, a hyphen, then 16 random bytes as 32 lowercase hexadecimal characters. Reject other hosts, ports outside 1024–65535 and any other syntax. The invitation expires after 90 seconds. A new invitation replaces the previous one.
2. The editor sends 16 random bytes. Mika sends another 16 random bytes. Concatenating them in that order gives the connection salt. Neither endpoint sends the invitation key.
3. A frame contains a four-byte big-endian length N, exactly N UTF-8 bytes of JSON and a 32-byte HMAC-SHA-256 tag. Require 1 ≤ N ≤ 4,194,304. The signed input, in order, is the one-byte ASCII direction (`M` from Mika or `I` from the editor), the 32-byte salt, a four-byte big-endian exchange counter and the **exact** N bytes. Use the decoded invitation key. Verify the tag using a constant-time library method before parsing. The implementation uses [ring](https://docs.rs/ring/latest/ring/hmac/) and [Node crypto](https://nodejs.org/api/crypto.html#cryptotimingsafeequala-b).
4. The editor proves it holds the key with counter zero and `{"hello":"mika.1"}`. Only then may Mika send the first request, at counter one. The editor validates Mika’s proof before inspecting the tab. Replies use the same counter as the preceding request. Allow only one request at a time. Increment for each exchange. Reject a changed direction, old counter, wrong key, bad length or invalid JSON by closing the stream.
5. Pairing permits no automatic reconnect. Missing replies, editor shutdown, leaving the tab, change of project, loss of trust and project revocation end or restrict the connection. An unanswered edit has **unknown** outcome. Never resend it.

HMAC authenticates the byte stream. It does not encrypt loopback traffic or protect a machine where another process can inspect Mika’s memory or read the pairing code. Use a trusted local host, private profile and private screen. Do not log payloads, codes or variables. A project, extension setting, launch URL or model response must never provide the code.

## Data contract

A request includes the immutable `task` string (task ID, dot, epoch), the absolute selected `root`, the absolute selected `path`, the original byte SHA-256 in `disk`, a short Unix millisecond `deadline` and an `action`. Reject an expired request before touching the editor. Only an already open active tab may satisfy it. An edit or reveal also receives `expected`, the exact previous document record.

The editor echoes `task` and supplies either an `error` or a `document`. Each document carries the product, PID, random per-window identifier, selected project and file, current document version, trust, dirty flag, current capabilities and a single sorted, half-open UTF-16 selection. Lines are one-based. The simple VS Code case looks like this.

```json
{
  "task": "7.1",
  "document": {
    "identity": {
      "product": "vscode",
      "pid": 1001,
      "window": "example-window",
      "root": "D:\\sample",
      "path": "D:\\sample\\file.ts"
    },
    "version": 4,
    "selection": [6, 10],
    "dirty": true,
    "trusted": true,
    "features": {
      "reveal": true,
      "edit": true,
      "diagnostics": true,
      "tests": false,
      "debug": false
    }
  },
  "text": "const held = false;\n",
  "diagnostics": [],
  "tests": []
}
```

| Action | Operation and required proof |
|---|---|
| `read` | Read at most 2 MiB of source, check the active tab and return the document and text. Include bounded diagnostics and source test hints. A newer version can only replace the old one on this explicit action or verified edit. |
| `ping` | Check identity and current metadata. Never include the source. Changed selection or version hides the old view until a fresh read. |
| `reveal` | Revalidate `expected` and `line`, scroll the same editor and leave its selection alone. Do not switch focus. |
| `replace` | Revalidate trust, active editor, single selection, clean state, disk, version, expected identity and deadline. Use the exact `replacement` in one undo group. Never save. Return the actual text and advanced document version. Mika compares all resulting bytes with the independently verified candidate. |

A diagnostic identifies `line`, a boolean `error` and a short plain-text `message`. A source test hint contains only `line` and `name`. Hints confer no launch permission and cannot count as passing tests. Errors are fixed identifiers. The common set includes `restricted`, `wrong_editor`, `expired`, `changed`, `unknown` and `unsupported`. No field contains an executable command.

## Visual Studio

For `product: "visual_studio"` the identity must additionally carry a `solution` object. The `solution` and `project` fields inside it are absolute local paths within the selected root. The solution must reside directly in that root. The strings `configuration`, `platform`, `project_configuration` and `project_platform` describe both active configurations. The `process` value is a positive debugger process ID when stopped in this source, otherwise null. A change to any of these fields ends the pairing. Trust requires a loaded solution and the owner's explicit per-pair choice for that exact path.

A clean read may include `stack` containing `pid` and at most twelve `frames` with a short `name` and a one-based `line` in the paired source. Only frames in that source may be sent. The PID must match the stopped process in the identity. These frames describe the last read. They do not prove that the debugger loaded this build or permit a step.

## JetBrains

For `product: "jetbrains"`, the identity contains a `jetbrains` object with `product`, `build`, `module`, `language` and `configuration`. Products are `idea`, `pycharm`, `webstorm`, `rider`, `clion`, `goland`, `phpstorm`, `rustrover` and `datagrip`. The build belongs to branch 243. An unknown module and an unbound configuration are represented as null. A configuration is just a `kind` and `name` from the file's module. Changes to identity require a new pairing.

The document carries `environment` with the current `indexing` and `symbols` flags, and a bounded list of loaded `modules`. The file extension, a matching enabled module and a synchronized PSI document are all required to expose declarations. Reads may include up to 32 `symbols` and 32 lexical `tests`, each with a line and a name. The optional `dialect` is the language ID of a project SQL file. While indexing, no declarations, configurations or test hints may be returned. Outside indexing, at most 12 module-bound `configurations` may accompany the reply. An optional one-based `paused_line` requires a clean file and the active debugger module. No environments, arguments, SQL statements, database connections or process controls are sent as configuration metadata.

## VS Code paused frames

The optional document field `pause` contains an opaque per-stop UUID `id` and the selected one-based `line`. It is present only after a matching DAP response for the selected thread, frame, local path and document version. A paused source must be clean with `features.edit` false. A different frame location invalidates the displayed data. As with all editor observations, this field conveys no permission to control the debugger.

## Owned exercise debugger

The desktop broker exposes four local actions outside the editor wire protocol. An editor never starts a process. `prepare_debug` checks a clean paired source against the exact verified JavaScript exercise and freezes the successful offline job, runtime path, version, file hashes and a fresh ticket. Only `start_debug` with that ticket permits a child. A ready plan expires after 90 seconds. `step_debug` accepts the ticket and one of `over`, `into` or `out` while paused. `stop_debug` cancels that ticket without requiring another read.

An inspector worker in the owned Node process observes its main thread. It opens no debugger socket. The runner checks the registered PID, V8 script ID, loaded module and driver bytes, runtime build, bound breakpoint, actual frames and the four allowed locals. It loads the reviewed bytes directly and sends no expression. Step out may use an extra temporary point in the driver's calling frame. A step is complete only after confirming the new position, removal of owned points, expected output, clean process exit and successful removal of the temporary directory. A missing exit or cleanup confirmation blocks a new operation in that connection.

Closing the scope, leaving the tab or disconnecting cancels the worker. The project holds a per-file lease throughout pairing. Observing a dirty buffer or attempting an edit retains the disk-transfer restriction for the lifetime of this copy, including after an unanswered replace.
