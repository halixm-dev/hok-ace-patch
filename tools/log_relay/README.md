# Log relay

A small Cloudflare Worker behind **Send log** in the Android and Windows apps. The app posts a log to it, it posts
the log to one Discord channel, and the player gets a six-character code to quote when asking for help.

The Discord webhook URL lives only in Cloudflare. Never put it in the app, the repository or a chat: anyone
who has it can post to the channel or delete the webhook.

## Set it up once

You need [Node.js](https://nodejs.org/) and a free Cloudflare account.

1. In Discord, choose a text channel for the logs. Everyone who can open that channel can read them, and the
   app tells players so. Open its settings > *Integrations* > *Webhooks* > *New Webhook*, and copy the URL. Do
   not reuse the release-notes webhook.
2. From this folder, sign in and publish the relay:

   ```powershell
   npx wrangler login
   ```

   ```powershell
   npx wrangler deploy
   ```

   The second command prints the relay's address, such as `https://hok-ace-log-relay.<name>.workers.dev`.
3. Store the webhook URL. The command asks for it, so it does not stay in your shell history:

   ```powershell
   npx wrangler secret put DISCORD_WEBHOOK_URL
   ```

4. Test it with the printed address. It answers with a code, and the same code appears in the channel:

   ```powershell
   Invoke-RestMethod -Method Post -ContentType 'text/plain' -Body 'app: relay test' -Uri 'https://<address>'
   ```

5. Give the address to the app's builds. It is public, so it is a variable and not a secret: on GitHub, open
   *Settings > Secrets and variables > Actions > Variables* and add `HOKACE_LOG_RELAY`. For a build on this PC,
   set `$env:HOKACE_LOG_RELAY` before `tools/ci/build_flutter_android.ps1` or
   `tools/ci/build_flutter_windows.ps1`.

A build without the address leaves every *Send log* button out.

The message in Discord leads with the player's answers, then names the app and the device. After a change to
`worker.mjs`, run `npx wrangler deploy` again. An older relay still accepts the log; it only leaves the answers out of
the message, and they are the first lines of the file.

## Limits

- One sender: 3 logs a minute. Everyone together: 20 a minute. Cloudflare counts these per location and only
  approximately. Change them in `wrangler.jsonc` and deploy again.
- One log: 8 MiB. The largest is about 4 MiB from a phone and 2 MiB from a PC.
- The relay keeps nothing. The sender's IP address is used for counting and is not logged or sent to Discord.

## If somebody abuses it

Close it with `npx wrangler secret delete DISCORD_WEBHOOK_URL`. The app then says the log was not sent. Set the secret again to reopen.

## Check

`node --test tools/log_relay/worker.test.mjs` from the repository root.
