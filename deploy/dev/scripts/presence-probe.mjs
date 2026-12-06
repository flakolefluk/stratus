import WebSocket from "ws";
import crypto from "node:crypto";

const key = "siren-key";
const secret = "siren-secret";
const channel = process.env.CHANNEL || "presence-test";
const count = Number(process.env.CLIENTS || 3);
const url = process.env.URL || "ws://127.0.0.1:18084";
const host = process.env.HOST || "ws.siren.local";

let succeeded = 0;
for (let i = 1; i <= count; i++) {
  const userId = String(100 + i);
  const ws = new WebSocket(`${url}/app/${key}?protocol=7&client=js&version=8.4.0&flash=false`, {
    headers: { Host: host },
  });
  ws.on("error", (e) => console.log(userId, "error", e.message));
  ws.on("message", (raw) => {
    const msg = JSON.parse(raw.toString());
    if (msg.event === "pusher:connection_established") {
      const socketId = JSON.parse(msg.data).socket_id;
      const channelData = JSON.stringify({ user_id: userId, user_info: { name: `user-${userId}` } });
      const signature = crypto.createHmac("sha256", secret).update(`${socketId}:${channel}:${channelData}`).digest("hex");
      ws.send(JSON.stringify({
        event: "pusher:subscribe",
        data: { channel, auth: `${key}:${signature}`, channel_data: channelData },
      }));
    } else if (msg.event === "pusher_internal:subscription_succeeded") {
      succeeded++;
      const payload = typeof msg.data === "string" ? JSON.parse(msg.data) : msg.data;
      const presence = payload?.presence;
      console.log(userId, "succeeded count=" + (presence?.count ?? "?"), "ids=" + JSON.stringify(presence?.ids ?? []));
      if (succeeded === count) setTimeout(() => process.exit(0), 500);
    } else if (msg.event === "pusher_internal:member_added") {
      console.log(userId, "member_added", msg.data);
    }
  });
}
setTimeout(() => { console.log("TIMEOUT succeeded=" + succeeded); process.exit(1); }, 15000);
