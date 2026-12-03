# What the luka launcher connects to

The launcher only talks to the services below, and only to install, update and start luka. It has no analytics, no
advertising and no tracking.

| Service | Why |
| --- | --- |
| client.luka.wtf | luka's signed update list, luka's own mods and renderers, and the launcher's own updates |
| piston-meta.mojang.com, launchermeta.mojang.com, libraries.minecraft.net, resources.download.minecraft.net | Minecraft itself, its libraries, sounds and language files (Mojang's servers, as Mojang's own launcher uses them) |
| meta.fabricmc.net, maven.fabricmc.net, maven.ornithemc.net, maven.legacyfabric.net, repo1.maven.org | the mod loader and the libraries luka's mods need |
| cdn.modrinth.com | mods by other authors that luka uses (for example Sodium), downloaded from their authors' own Modrinth pages |
| api.adoptium.net, corretto.aws | Java, when the version luka's update list names cannot be downloaded |
| login.live.com, login.microsoftonline.com, user.auth.xboxlive.com, xsts.auth.xboxlive.com, api.minecraftservices.com | only when you sign in with Microsoft, and at Play with a Microsoft account, to get your Minecraft login |
| api.luka.wtf | only when you press **Send logs** and then **Send** (see below) |

Every download is checked against the hash in luka's signed update list (or Mojang's and Fabric's own lists) before it
is used.

## What stays on your PC

Your settings (`launcher.properties`) and accounts (`accounts.properties`, with the Microsoft refresh token) stay in
your luka folder (`%LOCALAPPDATA%\Luka\luka` on Windows). Offline accounts are only a name. The launcher creates a random
install id once (`install-id.txt`); it is not your account and only appears in the game's crash reports and in logs
you choose to send.

## Send logs

Nothing is sent unless you press **Send logs** (Settings, or after a crash) and then **Send**. You choose the parts
(game log, crash report, launcher log, settings). Before anything leaves your PC the launcher removes sign-in tokens,
your PC's user name and computer name, e-mail addresses and IP addresses from it.
