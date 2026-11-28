import Want from "@ohos.app.ability.Want";
import {
  BridgeCallContext,
  BridgeTypedValue,
  AsyncPluginBase,
  BridgeContextRequirement,
} from "@ohos-rs/ability";

const OPEN_REQUEST_TYPE = "ohos.url.OpenRequest";
const OPEN_RESPONSE_TYPE = "ohos.url.OpenResponse";

// A mailto link goes to whatever handles sendToData; a web page goes to a
// browser through viewData plus the browsable entity. `openLink` is not used:
// it resolves App Linking targets only, so a plain https address started the
// browser without carrying the address to it.
const MAILTO_SCHEME = "mailto:";
const SEND_TO_DATA_ACTION = "ohos.want.action.sendToData";
const VIEW_DATA_ACTION = "ohos.want.action.viewData";
const BROWSABLE_ENTITY = "entity.system.browsable";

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
      const want: Want = request.url.startsWith(MAILTO_SCHEME)
        ? { action: SEND_TO_DATA_ACTION, uri: request.url }
        : { action: VIEW_DATA_ACTION, entities: [BROWSABLE_ENTITY], uri: request.url };
      await context.abilityContext.startAbility(want);
    } catch (error) {
      throw new Error(`open url failed: ${String(error)}`);
    }
    if (!context.isActive()) {
      throw new Error("Ability was destroyed while the URL was being opened");
    }
    return { typeName: OPEN_RESPONSE_TYPE, value: new UrlOpenResponse(true) };
  }
}
