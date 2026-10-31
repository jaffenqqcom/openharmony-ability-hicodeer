import Want from "@ohos.app.ability.Want";
import {
  BridgeCallContext,
  BridgeTypedValue,
  AsyncPluginBase,
  BridgeContextRequirement,
} from "@ohos-rs/ability";

const OPEN_REQUEST_TYPE = "ohos.url.OpenRequest";
const OPEN_RESPONSE_TYPE = "ohos.url.OpenResponse";

// `openLink` only resolves App Linking targets, which are http(s). A mailto
// link has to go through an implicit want instead, so the two schemes travel
// different paths to the system.
const MAILTO_SCHEME = "mailto:";
const SEND_TO_DATA_ACTION = "ohos.want.action.sendToData";

interface UrlOpenRequest {
  url: string;
}

class UrlOpenResponse {
  readonly accepted: boolean;

  constructor(accepted: boolean) {
    this.accepted = accepted;
  }
}

function isAbsoluteUrl(url: string): boolean {
  return url.indexOf("://") >= 0 || url.startsWith(MAILTO_SCHEME);
}

function parseOpenRequest(payload: BridgeTypedValue): UrlOpenRequest {
  if (payload.typeName !== OPEN_REQUEST_TYPE || typeof payload.value !== "object") {
    throw new Error(`ohos.url.open-url requires bridge type ${OPEN_REQUEST_TYPE}`);
  }
  const request = payload.value as UrlOpenRequest;
  if (typeof request.url !== "string" || !request.url.trim() || !isAbsoluteUrl(request.url)) {
    throw new Error("open-url.url must be an absolute URL with a scheme");
  }
  return request;
}

export class UrlPlugin extends AsyncPluginBase {
  readonly id = "ohos.url";
  readonly requires: BridgeContextRequirement[] = ["ability"];

  async invokeAsync(
    action: string,
    payload: BridgeTypedValue,
    context: BridgeCallContext,
  ): Promise<BridgeTypedValue> {
    if (action !== "open-url") {
      throw new Error(`Unsupported ohos.url action '${action}'`);
    }
    const request = parseOpenRequest(payload);
    try {
      if (request.url.startsWith(MAILTO_SCHEME)) {
        const want: Want = {
          action: SEND_TO_DATA_ACTION,
          uri: request.url,
        };
        await context.abilityContext.startAbility(want);
      } else {
        await context.abilityContext.openLink(request.url);
      }
    } catch (error) {
      throw new Error(`open url failed: ${String(error)}`);
    }
    if (!context.isActive()) {
      throw new Error("Ability was destroyed while the URL was being opened");
    }
    return { typeName: OPEN_RESPONSE_TYPE, value: new UrlOpenResponse(true) };
  }
}
