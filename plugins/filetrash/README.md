# @ohos-rs/ability-plugin-filetrash

Moves an absolute local path into the HarmonyOS system recycle bin, so the user can
restore it from the system file manager.

```typescript
import { fileManagerService } from "@kit.FileManagerServiceKit";
const trashUri = await fileManagerService.deleteToTrash(uri);
```

The plugin owns the path-to-URI conversion because the platform accepts only document
URIs (`file://docs/...`).

Restoring a trashed item has no third-party API on this platform: `@ohos.file.trash` is
a system interface reserved for the file manager. Callers that must undo a deletion have
to keep their own copy.

## Actions

- `delete-to-trash`
  - payload: `DeleteRequest { path }`
  - response: `DeleteResponse { trashUri }`
