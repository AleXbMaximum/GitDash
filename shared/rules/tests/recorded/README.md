# Recorded rules

Input/output cases recorded from today's TypeScript, so the Rust port in `shared/rules` can be
proven identical. Each file is one topic: `{"source", "notes"?, "cases"}`, one case per line:

```json
{"fn": "canPush", "name": "clean, 2 ahead", "context": {...}, "args": [ ... ], "result": ...}
```

`args` is the argument list and `result` the returned value, as plain JSON with every field
written out. Repositories are complete engine `Repo` objects in the engine's JSON field names.

| TypeScript value | JSON |
|---|---|
| `Set` | array, sorted by its JSON text |
| `Map` | array of `[key, value]` pairs, in insertion order |
| `undefined` (argument, array element or result) | `{"$undefined": true}` |
| object property that is `undefined` | the key is left out |
| `NaN`, `Infinity` | `{"$number": "NaN"}` |
| a thrown error | `{"$throws": "message"}` as the result |

`context` appears only where a rule reads something besides its arguments: `now` is the frozen
clock in Unix seconds, `timeZone` the local IANA zone, `platform` the presentation platform.

A topic's `notes` say where a result is a projection (for example repositories named by path),
where a private function was reached through its nearest exported caller, and which wording comes
from the host's ICU data. Sort orders that use `localeCompare` were recorded in en-US.

Where the TypeScript rule still exists, `npx vitest run src/test-support/recorded` from `app/` compares
it with its file, and `RECORD=1` in front writes the file again. Where it is gone, the file is the only
record of what it answered: Rust is compared with it, and nothing writes it again.
