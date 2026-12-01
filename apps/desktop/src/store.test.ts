import { beforeEach, describe, expect, it, vi } from "vitest";

import { finishedSummary } from "@/__fixtures__/run";
import { defaultSettings } from "@/__fixtures__/settings";
import { api } from "@/api";
import type { RunEvent } from "@/bindings/RunEvent";
import type { RunSummary } from "@/bindings/RunSummary";
import type { Settings } from "@/bindings/Settings";
import {
  answerTokens,
  sendToCardAnvil,
  startRun,
  useCardAnvil,
  useRun,
  useSettings,
} from "@/store";

// No Tauri here: the commands the store calls, and the modules that reach Tauri, are stand-ins.
vi.mock("@/api", () => ({
  api: {
    startRun: vi.fn<() => void>(),
    sendToCardAnvil: vi.fn<() => void>(),
    cardAnvilTaken: vi.fn<() => void>(),
    openCardAnvilSite: vi.fn<() => void>(),
    importTokens: vi.fn<() => void>(),
    saveSettings: vi.fn<() => void>(),
  },
}));
vi.mock("@/appWindow", () => ({ windowFrame: () => "custom" }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn<() => void>() }));

const startRunMock = vi.mocked(api.startRun);
const sendMock = vi.mocked(api.sendToCardAnvil);

/** Starts a run with `settings` as run 7, and returns what sends its events. */
async function started(settings: Settings): Promise<(event: RunEvent) => void> {
  let send: ((event: RunEvent) => void) | undefined;
  startRunMock.mockImplementation(async (_input, _settings, onEvent) => {
    send = onEvent;
    return 7;
  });
  useSettings.setState({ settings });
  await startRun({ kind: "list", text: "Karn, Scion of Urza" });
  if (!send) throw new Error("the run wasn't started");
  return send;
}

/** Lets the store's promises settle. */
const settle = () => new Promise((resolve) => setTimeout(resolve, 20));

const autoSend: Settings = { ...defaultSettings, autoSendToCardAnvil: true };

describe("sending a download to Card Anvil when it finishes", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    sendMock.mockResolvedValue({ outcome: "delivered", images: 5 });
    useRun.setState(useRun.getInitialState(), true);
    useCardAnvil.setState(useCardAnvil.getInitialState(), true);
  });

  it("sends the run's art once it finishes", async () => {
    const send = await started(autoSend);
    send({ event: "job", id: 1, status: { state: "resolving" } });
    await settle();
    expect(sendMock).not.toHaveBeenCalled();

    send({ event: "finished", summary: finishedSummary });
    await vi.waitFor(() => expect(sendMock).toHaveBeenCalledWith(7, null, autoSend));
    await vi.waitFor(() => expect(useCardAnvil.getState().sending).toBe(0));
  });

  it("follows the setting as it is when the run finishes", async () => {
    // Turned off during the run: not sent.
    let send = await started(autoSend);
    useSettings.setState({ settings: defaultSettings });
    send({ event: "finished", summary: finishedSummary });
    await settle();
    expect(sendMock).not.toHaveBeenCalled();

    // Turned on during the run: sent.
    useRun.setState(useRun.getInitialState(), true);
    send = await started(defaultSettings);
    useSettings.setState({ settings: autoSend });
    send({ event: "finished", summary: finishedSummary });
    await vi.waitFor(() => expect(sendMock).toHaveBeenCalledWith(7, null, autoSend));
  });

  it("sends a run that finishes before its id arrives", async () => {
    let resolveId: ((id: number) => void) | undefined;
    startRunMock.mockImplementation((_input, _settings, onEvent) => {
      onEvent({ event: "finished", summary: finishedSummary });
      return new Promise((resolve) => {
        resolveId = resolve;
      });
    });
    useSettings.setState({ settings: autoSend });
    const running = startRun({ kind: "list", text: "Karn, Scion of Urza" });
    await settle();
    expect(sendMock).not.toHaveBeenCalled();
    resolveId?.(9);
    await running;
    await vi.waitFor(() => expect(sendMock).toHaveBeenCalledWith(9, null, autoSend));
  });

  const unsent: [string, Settings, RunSummary][] = [
    ["was cancelled", autoSend, { ...finishedSummary, cancelled: 2 }],
    [
      "saved no art",
      autoSend,
      { ...finishedSummary, done: 0, partial: 0, mtgpicsFiles: 0, scryfallFiles: 0, webFiles: 0 },
    ],
    ["finished with the setting off", defaultSettings, finishedSummary],
  ];

  it.each(unsent)("doesn't send a run that %s", async (_, settings, summary) => {
    const send = await started(settings);
    send({ event: "finished", summary });
    await settle();
    expect(sendMock).not.toHaveBeenCalled();
  });
});

describe("sends to Card Anvil", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    useRun.setState({ ...useRun.getInitialState(), runId: 3 }, true);
    useCardAnvil.setState(useCardAnvil.getInitialState(), true);
    useSettings.setState({ settings: defaultSettings });
  });

  it("count as sending until the last of those that overlap is done", async () => {
    const answers: (() => void)[] = [];
    sendMock.mockImplementation(
      () =>
        new Promise((resolve) => {
          answers.push(() => resolve({ outcome: "delivered", images: 1 }));
        }),
    );
    const first = sendToCardAnvil([1]);
    const second = sendToCardAnvil([2]);
    expect(useCardAnvil.getState().sending).toBe(2);

    answers[0]?.();
    await first;
    expect(useCardAnvil.getState().sending).toBe(1);

    answers[1]?.();
    await second;
    expect(useCardAnvil.getState().sending).toBe(0);
  });

  it("doesn't count one Card Anvil may still take as sending", async () => {
    sendMock.mockResolvedValue({ outcome: "notYetTaken", images: 2, request: "abc-1" });
    // Watched for after the send has stopped waiting on it.
    const taken = vi.mocked(api.cardAnvilTaken).mockReturnValue(new Promise(() => {}));
    await sendToCardAnvil();
    expect(taken).toHaveBeenCalledWith("abc-1");
    expect(useCardAnvil.getState().sending).toBe(0);
  });

  it("stops counting one that fails", async () => {
    sendMock.mockRejectedValue("Couldn't start Card Anvil");
    await sendToCardAnvil();
    expect(useCardAnvil.getState().sending).toBe(0);
  });
});

describe("the tokens a run's cards make", () => {
  const importMock = vi.mocked(api.importTokens);
  const construct = {
    id: 2,
    label: "Construct (TDOM) 14",
    line: "Construct (TDOM) 14",
    images: 1,
  };

  beforeEach(() => {
    vi.clearAllMocks();
    importMock.mockResolvedValue();
    vi.mocked(api.saveSettings).mockResolvedValue();
    useRun.setState(useRun.getInitialState(), true);
  });

  it("asks, and adds the jobs the run adds", async () => {
    const send = await started(defaultSettings);
    send({
      event: "planned",
      jobs: [{ id: 1, label: "Karn, Scion of Urza (DOM) 1", line: "Karn", images: 1 }],
      skipped: [],
      folder: "/out",
    });
    send({ event: "tokensFound", tokens: ["Construct (TDOM) 14"] });
    await vi.waitFor(() => expect(useRun.getState().tokens).toEqual(["Construct (TDOM) 14"]));

    await answerTokens(true);
    expect(importMock).toHaveBeenCalledWith(7, true);
    expect(useRun.getState().tokens).toBeNull();
    expect(useSettings.getState().settings?.tokens).toBe("ask");

    send({ event: "added", jobs: [construct] });
    await vi.waitFor(() => expect(useRun.getState().jobs).toHaveLength(2));
    expect(useRun.getState().jobs[1]).toEqual({ ...construct, status: { state: "queued" } });
  });

  it.each([
    [true, "always"],
    [false, "never"],
  ] as const)("remembers importing them %s as %s", async (importThem, setting) => {
    const send = await started(defaultSettings);
    send({ event: "tokensFound", tokens: ["Construct (TDOM) 14"] });
    await vi.waitFor(() => expect(useRun.getState().tokens).not.toBeNull());

    await answerTokens(importThem, true);
    expect(importMock).toHaveBeenCalledWith(7, importThem);
    expect(useSettings.getState().settings?.tokens).toBe(setting);
  });

  it("stops asking once the run is over", async () => {
    const send = await started(defaultSettings);
    send({ event: "tokensFound", tokens: ["Construct (TDOM) 14"] });
    send({ event: "finished", summary: finishedSummary });
    await vi.waitFor(() => expect(useRun.getState().running).toBe(false));
    expect(useRun.getState().tokens).toBeNull();
    await answerTokens(true);
    expect(importMock).not.toHaveBeenCalled();
  });

  it("answers a run whose id hasn't arrived yet once it does", async () => {
    let resolveId: ((id: number) => void) | undefined;
    startRunMock.mockImplementation((_input, _settings, onEvent) => {
      onEvent({ event: "tokensFound", tokens: ["Construct (TDOM) 14"] });
      return new Promise((resolve) => {
        resolveId = resolve;
      });
    });
    useSettings.setState({ settings: defaultSettings });
    const running = startRun({ kind: "list", text: "Karn, Scion of Urza" });
    await vi.waitFor(() => expect(useRun.getState().tokens).not.toBeNull());
    const answered = answerTokens(true);
    await settle();
    expect(importMock).not.toHaveBeenCalled();
    resolveId?.(9);
    await running;
    await answered;
    expect(importMock).toHaveBeenCalledWith(9, true);
  });
});
