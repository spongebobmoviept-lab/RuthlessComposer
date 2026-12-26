# web-calls-and-sign-in
Read this when a driver uses `C4:url`, JSON, tokens, sign-in, or encryption.

## Limits of C4:url (measured on 3.4.2)
- One running transfer per host text, the rest waits in line. A long stream therefore blocks every other call to that host.
- Four transfers at once in all; a fifth waits and ends with a timeout after about 15 s. Queue your own calls.
- `Cancel()` does not stop a running transfer. It ends at its next callback that returns true, or at its timeout.
- A new transfer started inside `OnHeaders` or `OnBodyChunk` fails at once (error 2). Start it in `OnDone` or from a 1 ms timer.
- If a device streams and takes commands too, use a raw TCP client for the stream and `C4:url` for the commands.
- A GET answer is limited to about 4 MB. Files: the transfer's `:DownloadFile(url, file, folder, headers)` (3.3.1 and later).

## Options and redirects
- Always set `timeout` and `connect_timeout`: the default timeout is 300 s. `fail_on_error = false`, or the body of a 4xx is lost.
- Error 28 is a timeout. `err ~= 0` means no answer at all; then `responses` can be empty.
- Redirects are followed by themselves and carry your headers along, also the key. When you send a key, return true in `OnHeaders` for codes 300 to 399 and handle the new address yourself.
- Return true in `OnHeaders` or `OnBodyChunk` to stop an answer that is too big or of the wrong type.
- Device with a self-signed certificate: `ssl_verify_peer = false, ssl_verify_host = false`. Never for a service on the internet.
- `ssl_cabundle` takes a path in the driver and replaces the system's list; `ssl_cacerts` takes a full path and adds to it. Old controllers lack newer root certificates.
- Header names can come in small letters on the real controller and otherwise in a test: compare in small letters. Of several `Set-Cookie` lines only one may be left.
- The old `C4:urlGet` family answers in the global `ReceivedAsync`, where two calls mix. Use `C4:url()`.

## A small helper that leaks little
```lua
local calls, n = {}, 0
local function call(method, url, body, headers, cb)
  n = n + 1; local id = n
  calls[id] = { cb = cb }
  local t = C4:url():SetOptions({ fail_on_error = false, timeout = 15, connect_timeout = 5 })
  t:OnDone(function(_, rs, err, msg)
    local e = calls[id]; calls[id] = nil
    if not e then return end
    local r = rs and rs[#rs]
    if err ~= 0 or not r then return e.cb(nil, nil, msg or tostring(err)) end
    local ok, data = pcall(C4.JsonDecode, C4, r.body)
    e.cb(ok and data or r.body, r.code)
  end)
  if method == "GET" then t:Get(url, headers or {}) else t:Custom(url, method, body or "", headers or {}) end
end
```
- The callback knows only a number; everything big stands in a table and is taken out when done. Why: timers-and-memory.

## JSON
- `C4:JsonEncode` can write a Lua array as an object with keys "1", "2", and an empty one as `{}`. When a service needs an array, build that part as text yourself. When you read back your own list, accept text keys.
- Decode in `pcall(C4.JsonDecode, C4, text)`: an HTML error page instead of JSON must not stop the driver.
- A helper library may have decoded the body already: check `type(body)`.
- Check every field for nil. Services leave fields out or send null.

## Text and bytes
- `C4:Base64Encode` stops at a zero byte. For raw bytes use `C4:Hash`/`C4:HMAC` with HEX and convert, or encode by hand.
- Long BASE64 results are broken into lines of 64: take out `\n` before use in a header.
- `C4:Base64Decode` gives an empty text for fewer than 4 characters.

## Asking politely
- One poll at a time: when the last has no answer yet, skip. 60 s is enough for most cloud services. Wait longer after each fault.
- "Connection lost" is an event only after about 3 failed polls, or people get false alarms.
- Spread the start: twenty copies must not ask in the same second. A delay from the device id does it.
- One driver with the account and children for the devices asks once for all.

## Sign-in
- Best: sign in once at the cloud, fetch the device's local key, then work locally. It goes on without internet.
- Refresh the token about 5 min before it ends. One refresh at a time: two at once can make both tokens invalid.
- Save a new refresh token at once, before anything else uses it: many services accept the old one only once.
- Only 400 or 401 from the token address means "signed out". A timeout or 5xx does not: keep the token and try later. A driver that throws the token away on any fault makes people sign in again and again.
- When it is really refused: one event, a plain status, and stop calling.
- A client id made by the driver is made once per instance and kept.
- With the official OAuth library an older version left many timers behind (reported): look at the number of timers.
- A sign-in page served by the driver itself (with a QR code) is handy; close its port when done.
- The relay sign-in of Control4 needs an agreement with them. Do not plan on it.

## Keeping secrets
- Never in `print`, in the parameters of `C4:SendToDevice` (they can be logged), in an event, or in the address of a page.
- Copies of one driver can share an account through `C4:RegistrySetValue(key, value)` / `RegistryGetValue`; other drivers can read that.
- Encrypted persisted values were lost in one case after an update on 3.4.3 (cause unknown). When a value is missing, say "Sign in again", do not fail silently.

## Signing and encryption for a device's own protocol
- There: `C4:Hash` (MD5, SHA1, SHA256, SHA512) and `C4:HMAC`. From 3.4.1 also `require("openssl")` parts; X25519 and extra data for AEAD were missing there.
- `C4:Encrypt` with AES still works on 4.x though marked as old. Look whether a call exists before using it.
- At start check your crypto against a known answer from the standard, and show "Crypto check failed" if it differs. A wrong byte order looks like a wrong password.
- Heavy sums in plain Lua can take seconds and stop all drivers. Slice them into steps of about 40 ms with 1 ms timers.
- Digest sign-in is made by hand with MD5: use the nonce again until the device sends a new one. Cameras: Director does basic and digest itself.

## Services that are not official
- An app's private interface can change any day. Keep names and addresses in one place, show "Service changed" instead of an error, and have a local way or IR as a second way where possible.
- Read before you write: some devices want the whole set of fields back, and set the missing ones to 0.
