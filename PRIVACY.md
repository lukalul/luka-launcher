# What the luka launcher connects to

The launcher only talks to the services below, for the reasons given. It has no analytics, no advertising and no
tracking. This page is about the launcher only: the game it starts makes connections of its own (the servers you join,
luka's online features, crash reports).

| Service | Why |
| --- | --- |
| client.luka.wtf | luka's signed update list, luka's own mods and renderers, and the launcher's own updates |
| piston-meta.mojang.com, launchermeta.mojang.com, libraries.minecraft.net, resources.download.minecraft.net | Minecraft itself, its libraries, sounds and language files (Mojang's servers, as Mojang's own launcher uses them) |
| meta.fabricmc.net, maven.fabricmc.net, maven.ornithemc.net, maven.legacyfabric.net, repo1.maven.org | the mod loader and the libraries luka's mods need |
| cdn.modrinth.com | mods by other authors that luka uses (for example Sodium), downloaded from their authors' own Modrinth pages |
| github.com | Java (Eclipse Adoptium's own releases), and ffmpeg for the video editor when you press its download button |
| api.adoptium.net, corretto.aws | Java, when the version luka's update list names cannot be downloaded |
| login.live.com, login.microsoftonline.com, user.auth.xboxlive.com, xsts.auth.xboxlive.com, api.minecraftservices.com | only when you sign in with Microsoft, and at Play with a Microsoft account, to get your Minecraft login |
| sessionserver.mojang.com, textures.minecraft.net | the skin picture of the Microsoft accounts in your account list, asked for with the account's UUID; in the video editor also the skin of a player whose name you type in and press **Use** |
| api.mojang.com | only in the video editor, for that same button: finds the player with the name you typed |
| api.luka.wtf | whether your account has early access to idek or test versions of luka, their files, and **Send logs** (see below) |

Every download is checked against the hash in luka's signed update list (or the hash its own source publishes) before
it is used.

## What api.luka.wtf gets

- **Early-access check.** When the launcher starts, and when you choose another account, it asks whether the chosen
  Microsoft account has early access to idek, luka's own client in testing. It sends the account's UUID and nothing
  else. Offline accounts are never sent.
- **Playing idek** (only offered to accounts with early access). At Play the launcher signs in: it sends the account's
  UUID and name, the launcher's version, and a proof that the account is yours (the public part of the certificate
  Mojang gives your account, a signature made with it, and your skin entry signed by Mojang). Then it downloads idek.
  Your Microsoft and Minecraft logins are never sent to luka.
- **Test versions of luka.** At the same moments it asks whether the chosen Microsoft account may use test versions
  ("Branch" beside Play). It sends the account's UUID and nothing else; offline accounts are never sent. Only if the
  account has some does the launcher sign in, in the same way as for idek: to read their names, and at Play with a test
  version to download its files.
- **Send logs.** Only when you press it, see below.

As with any web request, each service also sees your IP address and the launcher's name (`luka-launcher/1.0`).

## What stays on your PC

Your settings (`launcher.properties`) and accounts (`accounts.properties`, with the Microsoft refresh token) stay in
your luka folder (`%LOCALAPPDATA%\Luka\luka` on Windows). Offline accounts are only a name. The launcher creates a random
install id once (`install-id.txt`); it is not your account and only goes along with the game's crash reports and with
logs you choose to send.

When it starts, when you add an account and when you press Play, the launcher downloads the list of banned accounts and
installs from api.luka.wtf, as hashes, and compares it with yours on your PC. Your accounts and the install id are not
sent for this. `bans.json` in your luka folder keeps the list and the hashes of the accounts used there. Only if one of
them is banned, a second `bans.json` lies beside the launcher's program; it goes away when the ban is lifted.

## Send logs

Nothing is sent unless you press **Send logs** (Settings, or after a crash) and then **Send**. You choose the parts
(game log, crash reports, FPS Profiler results, replay render logs, launcher log, settings, system and mod list). What
you write in the note, the install id, luka's and the launcher's version, the Minecraft version and the renderer go
along. Before anything leaves your PC the launcher removes sign-in tokens, your PC's user name and computer name,
e-mail addresses, IP addresses and the lines of game chat from it.
