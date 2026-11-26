import print from "@ohos.print";
import fileUri from "@ohos.file.fileuri";
import {
  BridgeCallContext,
  BridgeTypedValue,
  AsyncPluginBase,
  BridgeContextRequirement,
} from "@ohos-rs/ability";

const REQUEST_TYPE = "ohos.print.PrintRequest";
const RESPONSE_TYPE = "ohos.print.PrintResponse";

interface PrintPaths {
  paths: string[];
}

class PrintAccepted {
  readonly accepted: boolean;

  constructor(accepted: boolean) {
    this.accepted = accepted;
  }
}

function parsePaths(payload: BridgeTypedValue): string[] {
  if (payload.typeName !== REQUEST_TYPE || typeof payload.value !== "object") {
    throw new Error(`ohos.print.print-files requires bridge type ${REQUEST_TYPE}`);
  }
  const request = payload.value as PrintPaths;
  if (!Array.isArray(request.paths) || request.paths.length === 0) {
    throw new Error("print-files needs at least one path");
  }
  for (const path of request.paths) {
    if (typeof path !== "string" || !path.trim() || !path.startsWith("/")) {
      throw new Error("print-files paths must be absolute local paths");
    }
  }
  return request.paths;
}

// The system print page and its job live in ArkTS; this plugin only runs the page and waits
// for the outcome, so the Rust side learns "a job started" or "the user dismissed it".
export class PrintPlugin extends AsyncPluginBase {
  readonly id = "ohos.print";
  readonly requires: BridgeContextRequirement[] = ["ability"];

  async invokeAsync(
    action: string,
    payload: BridgeTypedValue,
    context: BridgeCallContext,
  ): Promise<BridgeTypedValue> {
    if (action === "print-files") {
      return this.printFiles(payload, context);
    }
    throw new Error(`Unsupported ohos.print action '${action}'`);
  }

  private async printFiles(
    payload: BridgeTypedValue,
    context: BridgeCallContext,
  ): Promise<BridgeTypedValue> {
    const paths = parsePaths(payload);
    const uris: string[] = paths.map((path: string) => {
      try {
        return fileUri.getUriFromPath(path);
      } catch (error) {
        throw new Error(`could not map '${path}' to a file URI: ${String(error)}`);
      }
    });
    let task: print.PrintTask;
    try {
      task = await print.print(uris, context.abilityContext);
    } catch (error) {
      throw new Error(`the print page did not start: ${String(error)}`);
    }
    const accepted = await this.settled(task);
    if (!context.isActive()) {
      throw new Error("Ability was destroyed while the print page was open");
    }
    return { typeName: RESPONSE_TYPE, value: new PrintAccepted(accepted) };
  }

  // succeed means a job started; cancel means the person closed the page. A failed job is an
  // error, because the caller must not report "printed" for it.
  private settled(task: print.PrintTask): Promise<boolean> {
    return new Promise<boolean>((resolve, reject) => {
      task.on("succeed", () => resolve(true));
      task.on("cancel", () => resolve(false));
      task.on("fail", () => reject(new Error("the print job failed")));
    });
  }
}
