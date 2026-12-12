// SyncPlay end to end: the real binary, two Jellyfin logins, one raw WebSocket
// per session. No browser: the protocol is what real clients speak, so the test
// asserts the HTTP statuses, the group state and the messages a client receives.
// Needs Node 22 or newer for the global WebSocket.
import { expect, test } from "./fixtures.ts";

type Msg = { MessageType: string; Data: any };
type Item = { id: string; kind: string };

const base = () => process.env.ONERARRT_BASE_URL!;

/** A Jellyfin login: any name is accepted and gets its own token. */
async function login(name: string): Promise<string> {
  const r = await fetch(`${base()}/Users/AuthenticateByName`, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ Username: name, Pw: "" }),
  });
  expect(r.ok, `login ${name}`).toBe(true);
  return (await r.json()).AccessToken as string;
}

async function call(token: string | undefined, path: string, body?: unknown) {
  const r = await fetch(`${base()}${path}`, {
    method: body === undefined ? "GET" : "POST",
    headers: {
      "content-type": "application/json",
      ...(token ? { "x-emby-token": token } : {}),
    },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  const text = await r.text();
  return { status: r.status, json: text ? JSON.parse(text) : null };
}

/** The `/socket` event bus of one session, with a cursor for each assertion. */
async function bus(token?: string) {
  const query = token ? `?api_key=${token}` : "";
  const ws = new WebSocket(base().replace("http", "ws") + "/socket" + query);
  const seen: Msg[] = [];
  ws.addEventListener("message", (e) => seen.push(JSON.parse(String(e.data))));
  await new Promise<void>((resolve, reject) => {
    ws.addEventListener("open", () => resolve(), { once: true });
    ws.addEventListener("error", () => reject(new Error("socket failed")), { once: true });
  });
  return {
    /** The next message of `type` (optionally matching `where`) after `from`. */
    async next(type: string, from = 0, where?: (m: Msg) => boolean): Promise<Msg> {
      const end = Date.now() + 5_000;
      for (;;) {
        const hit = seen.slice(from).find((m) => m.MessageType === type && (!where || where(m)));
        if (hit) return hit;
        if (Date.now() > end) throw new Error(`no ${type} after ${from}: ${JSON.stringify(seen)}`);
        await new Promise((r) => setTimeout(r, 50));
      }
    },
    /** Settle, then return every SyncPlay message this socket received. */
    async syncplay(settle = 400): Promise<Msg[]> {
      await new Promise((r) => setTimeout(r, settle));
      return seen.filter((m) => m.MessageType.startsWith("SyncPlay"));
    },
    /** Wait `settle` ms, then the messages of `type` received after `from`. */
    async quiet(type: string, from: number, settle = 400): Promise<Msg[]> {
      await new Promise((r) => setTimeout(r, settle));
      return seen.slice(from).filter((m) => m.MessageType === type);
    },
    cursor: () => seen.length,
    close: () => ws.close(),
  };
}

/** SyncPlay needs the `syncplay` feature, so a plain build answers 404. */
async function requireSyncPlay() {
  const { status } = await call(undefined, "/SyncPlay/List");
  test.skip(status === 404, "binary built without --features syncplay");
}

async function movie(): Promise<string> {
  const items = (await (await fetch(`${base()}/api/v1/items`)).json()) as Item[];
  return items.find((i) => i.kind === "Movie")!.id;
}

// The group and its members are shared state, so these run in order.
test.describe.configure({ mode: "serial" });

test("create, join and leave follow the auth token, not the body", async ({ own }) => {
  await requireSyncPlay();
  const alice = await login("alice");
  const bob = await login("bob");
  const carol = await login("carol");
  const ws = await bus(alice);
  const outsider = await bus(carol);

  let at = ws.cursor();
  const created = await call(alice, "/SyncPlay/New", { GroupName: "Movie night" });
  expect(created.status).toBe(200);
  const group = created.json;
  expect(group).toMatchObject({ GroupName: "Movie night", State: "Idle", Participants: ["alice"] });
  expect(group.GroupId).toBeTruthy();
  expect(group).toHaveProperty("LastUpdatedAt");

  const joined = await ws.next("SyncPlayGroupUpdate", at);
  expect(joined.Data).toMatchObject({ Type: "GroupJoined", GroupId: group.GroupId });
  expect(joined.Data.Data.GroupId).toBe(group.GroupId);

  // No SessionId in the body: the token is the session, as in Jellyfin.
  at = ws.cursor();
  expect((await call(bob, "/SyncPlay/Join", { GroupId: group.GroupId })).status).toBe(204);
  const info = await call(undefined, `/SyncPlay/${group.GroupId}`);
  expect(info.json.Participants).toEqual(["alice", "bob"]);
  const userJoined = await ws.next("SyncPlayGroupUpdate", at, (m) => m.Data.Type === "UserJoined");
  expect(userJoined.Data.Data).toBe("bob");

  // Updates address the group's sockets, not every socket on the server.
  expect(await outsider.syncplay()).toEqual([]);

  // A member of a different group cannot drive this one.
  expect((await call(carol, "/SyncPlay/Pause", { GroupId: group.GroupId })).status).toBe(403);

  at = ws.cursor();
  expect((await call(bob, "/SyncPlay/Leave", {})).status).toBe(204);
  expect((await call(undefined, `/SyncPlay/${group.GroupId}`)).json.Participants).toEqual(["alice"]);
  await ws.next("SyncPlayGroupUpdate", at, (m) => m.Data.Type === "UserLeft");

  // Leaving twice is a no-op that tells the client it is not in a group.
  const bobBus = await bus(bob);
  at = bobBus.cursor();
  expect((await call(bob, "/SyncPlay/Leave", {})).status).toBe(204);
  await bobBus.next("SyncPlayGroupUpdate", at, (m) => m.Data.Type === "NotInGroup");

  const listed = await call(undefined, "/SyncPlay/List");
  expect(listed.json.map((g: any) => g.GroupId)).toContain(group.GroupId);
  bobBus.close();
  outsider.close();
  ws.close();
});

test("the shared queue drives Unpause, Pause, Seek, Next and Stop", async ({ own }) => {
  await requireSyncPlay();
  const alice = await login("alice");
  const bob = await login("bob");
  const item = await movie();
  const ws = await bus(alice);

  const created = await call(alice, "/SyncPlay/New", { GroupName: "Queue" });
  const groupId = created.json.GroupId as string;
  expect((await call(bob, "/SyncPlay/Join", { GroupId: groupId })).status).toBe(204);

  let at = ws.cursor();
  const queued = await call(alice, "/SyncPlay/SetNewQueue", {
    PlayingQueue: [item, item],
    PlayingItemPosition: 0,
    StartPositionTicks: 0,
  });
  expect(queued.status).toBe(204);
  const playlist = await ws.next("SyncPlayGroupUpdate", at, (m) => m.Data.Type === "PlayQueue");
  expect(playlist.Data.Data).toMatchObject({
    Reason: "NewPlaylist",
    PlayingItemIndex: 0,
    IsPlaying: true,
    RepeatMode: "RepeatNone",
    ShuffleMode: "Sorted",
  });
  expect(playlist.Data.Data.Playlist).toHaveLength(2);
  expect(playlist.Data.Data.Playlist[0].ItemId).toBe(item);
  const first = playlist.Data.Data.Playlist[0].PlaylistItemId as string;

  const start = await ws.next("SyncPlayCommand", at);
  expect(start.Data).toMatchObject({ Command: "Unpause", PositionTicks: 0, PlaylistItemId: first });
  expect(start.Data.EmittedAt).toBeTruthy();
  expect(start.Data.When).toBeTruthy();
  expect((await call(undefined, `/SyncPlay/${groupId}`)).json.State).toBe("Playing");

  at = ws.cursor();
  expect((await call(bob, "/SyncPlay/Pause", { PositionTicks: 10_000_000 })).status).toBe(204);
  expect((await ws.next("SyncPlayCommand", at)).Data).toMatchObject({
    Command: "Pause",
    PositionTicks: 10_000_000,
  });
  expect((await call(undefined, `/SyncPlay/${groupId}`)).json.State).toBe("Paused");

  at = ws.cursor();
  expect((await call(bob, "/SyncPlay/Seek", { PositionTicks: 42_000_000 })).status).toBe(204);
  expect((await ws.next("SyncPlayCommand", at)).Data).toMatchObject({
    Command: "Seek",
    PositionTicks: 42_000_000,
  });

  at = ws.cursor();
  expect((await call(bob, "/SyncPlay/NextItem", {})).status).toBe(204);
  const next = await ws.next("SyncPlayGroupUpdate", at, (m) => m.Data.Type === "PlayQueue");
  expect(next.Data.Data.PlayingItemIndex).toBe(1);
  const command = await ws.next("SyncPlayCommand", at);
  expect(command.Data.Command).toBe("Unpause");
  expect(command.Data.PlaylistItemId).toBe(next.Data.Data.Playlist[1].PlaylistItemId);

  at = ws.cursor();
  expect((await call(alice, "/SyncPlay/Stop", {})).status).toBe(204);
  expect((await ws.next("SyncPlayCommand", at)).Data.Command).toBe("Stop");
  const stopped = await call(undefined, `/SyncPlay/${groupId}`);
  expect(stopped.json.State).toBe("Idle");
  ws.close();
});

test("a buffering member holds the group until it reports Ready", async ({ own }) => {
  await requireSyncPlay();
  const alice = await login("alice");
  const bob = await login("bob");
  const item = await movie();
  const ws = await bus(alice);

  const groupId = (await call(alice, "/SyncPlay/New", { GroupName: "Wait" })).json
    .GroupId as string;
  expect((await call(bob, "/SyncPlay/Join", { GroupId: groupId })).status).toBe(204);
  const queued = await call(alice, "/SyncPlay/SetNewQueue", {
    PlayingQueue: [item],
    PlayingItemPosition: 0,
  });
  expect(queued.status).toBe(204);
  const playlist = await ws.next("SyncPlayGroupUpdate", 0, (m) => m.Data.Type === "PlayQueue");
  const playlistItemId = playlist.Data.Data.Playlist[0].PlaylistItemId as string;

  // Bob buffers: the group waits instead of sending Unpause.
  let at = ws.cursor();
  expect(
    (
      await call(bob, "/SyncPlay/Buffering", {
        IsPlaying: true,
        PlaylistItemId: playlistItemId,
      })
    ).status,
  ).toBe(204);
  const waiting = await ws.next("SyncPlayGroupUpdate", at, (m) => m.Data.Type === "StateUpdate");
  expect(waiting.Data.Data).toMatchObject({ State: "Waiting", Reason: "Buffer" });
  expect((await call(undefined, `/SyncPlay/${groupId}`)).json.State).toBe("Waiting");

  at = ws.cursor();
  expect((await call(alice, "/SyncPlay/Unpause", {})).status).toBe(204);
  expect(await ws.quiet("SyncPlayCommand", at)).toEqual([]);
  expect((await call(undefined, `/SyncPlay/${groupId}`)).json.State).toBe("Waiting");

  // Bob is ready: the held Unpause reaches the group.
  at = ws.cursor();
  expect((await call(bob, "/SyncPlay/Ready", {})).status).toBe(204);
  const released = await ws.next("SyncPlayCommand", at);
  expect(released.Data).toMatchObject({ Command: "Unpause", PlaylistItemId: playlistItemId });
  expect((await call(undefined, `/SyncPlay/${groupId}`)).json.State).toBe("Playing");

  // SetIgnoreWait takes a buffering member out of the wait at once.
  await call(bob, "/SyncPlay/Buffering", { IsPlaying: true });
  expect((await call(undefined, `/SyncPlay/${groupId}`)).json.State).toBe("Waiting");
  expect((await call(bob, "/SyncPlay/SetIgnoreWait", { IgnoreWait: true })).status).toBe(204);
  expect((await call(undefined, `/SyncPlay/${groupId}`)).json.State).toBe("Playing");
  ws.close();
});

test("Ping moves When ahead of EmittedAt", async ({ own }) => {
  await requireSyncPlay();
  const alice = await login("alice");
  const ws = await bus(alice);
  const groupId = (await call(alice, "/SyncPlay/New", { GroupName: "Ping" })).json.GroupId as string;

  expect((await call(alice, "/SyncPlay/Ping", { Ping: 500 })).status).toBe(204);
  const at = ws.cursor();
  expect((await call(alice, "/SyncPlay/Pause", {})).status).toBe(204);
  const command = (await ws.next("SyncPlayCommand", at)).Data;
  const offset = Date.parse(command.When) - Date.parse(command.EmittedAt);
  expect(offset).toBeGreaterThanOrEqual(400);
  expect(offset).toBeLessThanOrEqual(600);
  ws.close();
});

test("an item outside the library is refused", async ({ own }) => {
  await requireSyncPlay();
  const alice = await login("alice");
  const ws = await bus(alice);
  const groupId = (await call(alice, "/SyncPlay/New", { GroupName: "Library" })).json
    .GroupId as string;

  const at = ws.cursor();
  const refused = await call(alice, "/SyncPlay/SetNewQueue", { PlayingQueue: ["not-an-item"] });
  expect(refused.status).toBe(403);
  const denied = await ws.next(
    "SyncPlayGroupUpdate",
    at,
    (m) => m.Data.Type === "LibraryAccessDenied",
  );
  expect(denied.Data).toMatchObject({ Type: "LibraryAccessDenied", GroupId: groupId });
  expect((await call(undefined, `/SyncPlay/${groupId}`)).json.State).toBe("Idle");
  ws.close();
});

test("closing the socket removes the member from its group", async ({ own }) => {
  await requireSyncPlay();
  const alice = await login("alice");
  const bob = await login("bob");
  const groupId = (await call(alice, "/SyncPlay/New", { GroupName: "Presence" })).json
    .GroupId as string;
  const bobBus = await bus(bob);
  expect((await call(bob, "/SyncPlay/Join", { GroupId: groupId })).status).toBe(204);
  expect((await call(undefined, `/SyncPlay/${groupId}`)).json.Participants).toEqual([
    "alice",
    "bob",
  ]);

  bobBus.close();
  await expect
    .poll(async () => (await call(undefined, `/SyncPlay/${groupId}`)).json.Participants, {
      timeout: 5_000,
    })
    .toEqual(["alice"]);
});

test("Ready, Buffering, SetIgnoreWait and Ping need membership", async ({ own }) => {
  await requireSyncPlay();
  const alice = await login("alice");
  const bob = await login("bob");
  const groupId = (await call(alice, "/SyncPlay/New", { GroupName: "Wait" })).json.GroupId as string;
  expect((await call(bob, "/SyncPlay/Join", { GroupId: groupId })).status).toBe(204);

  for (const path of ["Ready", "Buffering", "SetIgnoreWait", "Ping"]) {
    expect((await call(bob, `/SyncPlay/${path}`, { GroupId: groupId })).status, path).toBe(204);
  }
  expect((await call(undefined, `/SyncPlay/${groupId}`)).json.Participants).toEqual(["alice", "bob"]);

  // Presence is refreshed, not granted: a stranger still cannot join in.
  const carol = await login("carol");
  expect((await call(carol, "/SyncPlay/Ping", { GroupId: groupId })).status).toBe(403);
});

test("New from a member moves them out of their previous group", async ({ own }) => {
  await requireSyncPlay();
  const alice = await login("alice");
  const first = (await call(alice, "/SyncPlay/New", { GroupName: "First" })).json.GroupId as string;
  const second = (await call(alice, "/SyncPlay/New", { GroupName: "Second" })).json
    .GroupId as string;

  expect(second).not.toBe(first);
  // The empty group is gone rather than left behind with no members.
  expect((await call(undefined, `/SyncPlay/${first}`)).status).toBe(404);
  expect((await call(undefined, `/SyncPlay/${second}`)).json.Participants).toEqual(["alice"]);
});
