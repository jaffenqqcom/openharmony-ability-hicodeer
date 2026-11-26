import { textToSpeech } from "@kit.CoreSpeechKit";
import {
  AsyncPluginBase,
  BridgeCallContext,
  BridgeContextRequirement,
  BridgeTypedValue,
} from "@ohos-rs/ability";

const REQUEST_TYPE = "ohos.tts.SpeakRequest";
const STOP_REQUEST_TYPE = "ohos.tts.StopRequest";
const RESPONSE_TYPE = "ohos.tts.SpeakResponse";

/// Playback estimate, used only when the engine never reports the second
/// completion: a character takes roughly this long at the default rate.
const PLAYBACK_MS_PER_CHARACTER: number = 220;
const MIN_PLAYBACK_MS: number = 800;
const MAX_PLAYBACK_MS: number = 20000;
/// The offline Mandarin voice that ships with the system (聆小珊).
const OFFLINE_MANDARIN_VOICE: number = 13;

interface SpeakPayload {
  text: string;
  language?: string;
}

class SpeakResult {
  readonly spoken: boolean;

  constructor(spoken: boolean) {
    this.spoken = spoken;
  }
}

/// One engine per language; switching rebuilds it.
let engine: textToSpeech.TextToSpeechEngine | undefined = undefined;
let engineLanguage = "";

/// Utterances in flight, by request id. Several may overlap: each speak call
/// keeps its own hook, so one ending (or being stopped) never strands another.
const pendings = new Map<string, (ok: boolean, detail: string) => void>();

function settleUtterance(requestId: string, ok: boolean, detail: string): void {
  let settle = pendings.get(requestId);
  if (settle === undefined && pendings.size === 1) {
    // Some engines answer with a decorated request id. With one utterance in
    // flight the answer can only belong to it, so that case still settles.
    pendings.forEach((only: (ok: boolean, detail: string) => void): void => {
      settle = only;
    });
  }
  if (settle === undefined) {
    console.warn(`ohos.tts: no utterance waits for ${requestId}`);
    return;
  }
  settle(ok, detail);
}

function listen(target: textToSpeech.TextToSpeechEngine): void {
  target.setListener({
    onStart: (requestId: string, response: Object): void => {
      console.info(`ohos.tts: start ${requestId}`);
    },
    onComplete: (requestId: string, response: Object): void => {
      settleUtterance(requestId, true, "complete");
    },
    onStop: (requestId: string, response: Object): void => {
      settleUtterance(requestId, true, "stop");
    },
    onError: (requestId: string, errorCode: number, errorMessage: string): void => {
      console.error(`ohos.tts: error ${requestId} code=${errorCode} message=${errorMessage}`);
      settleUtterance(requestId, false, `${errorCode}: ${errorMessage}`);
    },
  });
}

/// The engine wants a full BCP-47 name ("zh-CN"); callers pass short codes
/// ("zh", "zh-Hant", "en") from their own language files.
function engineLanguageFor(lang: string): string {
  const code = lang.replace("_", "-").toLowerCase();
  if (code.startsWith("zh")) {
    const traditional = code.includes("hant") || code.includes("tw") || code.includes("hk") || code.includes("mo");
    return traditional ? "zh-TW" : "zh-CN";
  }
  if (code.startsWith("en")) {
    return "en-US";
  }
  if (code.length >= 5 && code.includes("-")) {
    return lang.replace("_", "-");
  }
  return "zh-CN";
}

async function ensureEngine(lang: string): Promise<textToSpeech.TextToSpeechEngine> {
  const wanted = engineLanguageFor(lang);
  if (engine !== undefined && engineLanguage === wanted) {
    return engine;
  }
  if (engine !== undefined) {
    try {
      await engine.shutdown();
    } catch (error) {
      console.warn(`ohos.tts: shutting the old engine down failed: ${String(error)}`);
    }
    engine = undefined;
  }
  // online: 1 is the on-device engine (0, the cloud one, is not offered).
  // isBackStage keeps playback alive while the window loses audio focus.
  const extra: Record<string, Object> = {
    "style": "interaction-broadcast",
    "locate": "CN",
    "name": "openharmony-ability",
    "isBackStage": true,
  };
  const params: textToSpeech.CreateEngineParams = {
    language: wanted,
    person: OFFLINE_MANDARIN_VOICE,
    online: 1,
    extraParams: extra,
  };
  try {
    engine = await textToSpeech.createEngine(params);
  } catch (error) {
    throw new Error(`createEngine failed: ${JSON.stringify(error)}`);
  }
  engineLanguage = wanted;
  listen(engine);
  return engine;
}

function parseRequest(payload: BridgeTypedValue): SpeakPayload {
  if (payload.typeName !== REQUEST_TYPE || typeof payload.value !== "object") {
    throw new Error(`ohos.tts.speak requires bridge type ${REQUEST_TYPE}`);
  }
  const request = payload.value as SpeakPayload;
  if (typeof request.text !== "string" || request.text.trim().length === 0) {
    throw new Error("ohos.tts.speak needs a non-empty text");
  }
  return request;
}

function playbackEstimate(textLength: number): number {
  const estimate = textLength * PLAYBACK_MS_PER_CHARACTER;
  return Math.min(MAX_PLAYBACK_MS, Math.max(MIN_PLAYBACK_MS, estimate));
}

/**
 * Text to speech through the platform's engine (Core Speech Kit on HarmonyOS).
 *
 * `speak` resolves when the utterance has been spoken, so the caller can move on to the
 * next paragraph; `stop` interrupts it. A stopped engine does not reliably speak again on
 * some devices, so `stop` shuts it down and the next utterance rebuilds it.
 */
export class SpeakPlugin extends AsyncPluginBase {
  readonly id = "ohos.tts";
  readonly requires: BridgeContextRequirement[] = ["ability"];

  async invokeAsync(
    action: string,
    payload: BridgeTypedValue,
    _context: BridgeCallContext,
  ): Promise<BridgeTypedValue> {
    if (action === "stop") {
      if (payload.typeName !== STOP_REQUEST_TYPE) {
        throw new Error(`ohos.tts.stop requires bridge type ${STOP_REQUEST_TYPE}`);
      }
      if (engine !== undefined) {
        try {
          await engine.shutdown();
        } catch (error) {
          console.warn(`ohos.tts: shutdown failed: ${String(error)}`);
        }
        engine = undefined;
        engineLanguage = "";
      }
      // Release every waiter: nothing is being spoken any more.
      const ids: string[] = [];
      pendings.forEach((_settle: (ok: boolean, detail: string) => void, id: string): void => {
        ids.push(id);
      });
      for (const id of ids) {
        const settle = pendings.get(id);
        if (settle !== undefined) {
          settle(true, "stopped");
        }
      }
      return { typeName: RESPONSE_TYPE, value: new SpeakResult(true) };
    }
    if (action !== "speak") {
      throw new Error(`Unsupported ohos.tts action '${action}'`);
    }
    const request = parseRequest(payload);
    const speech = await ensureEngine(request.language ?? "zh-CN");
    const extra: Record<string, Object> = {
      "style": "interaction-broadcast",
      "locate": "CN",
    };
    // The request ID may hold letters, digits and Chinese characters only.
    const requestId = `abilitytts${Date.now()}`;
    const params: textToSpeech.SpeakParams = {
      requestId: requestId,
      extraParams: extra,
    };
    await new Promise<void>((resolve: () => void, reject: (reason: Error) => void): void => {
      let finished = false;
      let fallback: number | undefined = undefined;
      const finish = (ok: boolean, detail: string): void => {
        if (finished) {
          return;
        }
        finished = true;
        pendings.delete(requestId);
        if (fallback !== undefined) {
          clearTimeout(fallback);
          fallback = undefined;
        }
        if (ok) {
          resolve();
        } else {
          reject(new Error(detail));
        }
      };
      let synthesised = false;
      pendings.set(requestId, (ok: boolean, detail: string): void => {
        if (!ok) {
          finish(false, detail);
          return;
        }
        if (detail !== "complete") {
          finish(true, detail);
          return;
        }
        if (synthesised) {
          // The second completion is the end of playback.
          finish(true, "played");
          return;
        }
        // The first completion says the audio is ready, not that it has been
        // heard. The hook stays installed for the second one; the estimate only
        // ends utterances whose engine never sends it.
        synthesised = true;
        fallback = setTimeout((): void => finish(true, "played"), playbackEstimate(request.text.length));
      });
      speech.speak(request.text, params);
    });
    return { typeName: RESPONSE_TYPE, value: new SpeakResult(true) };
  }
}
