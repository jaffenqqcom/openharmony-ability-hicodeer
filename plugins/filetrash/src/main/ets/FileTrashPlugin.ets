import fileUri from "@ohos.file.fileuri";
import { fileManagerService } from "@kit.FileManagerServiceKit";
import {
  BridgeCallContext,
  BridgeTypedValue,
  AsyncPluginBase,
  BridgeContextRequirement,
} from "@ohos-rs/ability";

const DELETE_REQUEST_TYPE = "ohos.filetrash.DeleteRequest";
const DELETE_RESPONSE_TYPE = "ohos.filetrash.DeleteResponse";

interface DeleteRequest {
  path: string;
}

class DeleteResponse {
  readonly trashUri: string;

  constructor(trashUri: string) {
    this.trashUri = trashUri;
  }
}

function parseDeleteRequest(payload: BridgeTypedValue): DeleteRequest {
  if (payload.typeName !== DELETE_REQUEST_TYPE || typeof payload.value !== "object") {
    throw new Error(`ohos.filetrash.delete-to-trash requires bridge type ${DELETE_REQUEST_TYPE}`);
  }
  const request = payload.value as DeleteRequest;
  if (typeof request.path !== "string" || !request.path.trim() || !request.path.startsWith("/")) {
    throw new Error("delete-to-trash.path must be an absolute local path");
  }
  return request;
}

/**
 * The recycle bin only accepts document URIs, so the absolute path is converted here and
 * nothing URI-shaped crosses the bridge.
 */
function pathToFileUri(path: string): string {
  try {
    return fileUri.getUriFromPath(path);
  } catch (error) {
    throw new Error(`could not map '${path}' to a file URI: ${String(error)}`);
  }
}

export class FileTrashPlugin extends AsyncPluginBase {
  readonly id = "ohos.filetrash";
  readonly requires: BridgeContextRequirement[] = ["ability"];

  async invokeAsync(
    action: string,
    payload: BridgeTypedValue,
    context: BridgeCallContext,
  ): Promise<BridgeTypedValue> {
    if (action === "delete-to-trash") {
      return this.deleteToTrash(payload, context);
    }
    throw new Error(`Unsupported ohos.filetrash action '${action}'`);
  }

  private async deleteToTrash(
    payload: BridgeTypedValue,
    context: BridgeCallContext,
  ): Promise<BridgeTypedValue> {
    const request = parseDeleteRequest(payload);
    // Checked before the move, never after: once the system has taken the item the deletion
    // has happened, and reporting a destroyed ability as a failure would make the caller
    // treat a completed move as an error.
    if (!context.isActive()) {
      throw new Error("Ability is not active; refusing to move the path to the recycle bin");
    }
    const uri = pathToFileUri(request.path);
    let trashUri: string = "";
    try {
      trashUri = await fileManagerService.deleteToTrash(uri);
    } catch (error) {
      throw new Error(`deleteToTrash failed for '${request.path}': ${String(error)}`);
    }
    return { typeName: DELETE_RESPONSE_TYPE, value: new DeleteResponse(trashUri) };
  }
}
