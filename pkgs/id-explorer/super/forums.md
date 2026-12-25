# Super • forums and cabinet chat

Part of #31051. Super itself has forums (Announcements, General,
Help & questions, Ideas), and every cabinet has its own forums
(General, Strategy & tips, Bugs & broken mechanics, Scores & challenges).
The Forums (phpbb) cabinet opens the Super forums; any other cabinet's
panel offers "<cabinet> forums" plus Cabinet chat, and the hotel menu
offers Super forums.

`forums.mjs` scopes data by `super` or cabinet id through the host's
profile-scoped `api.local`/`api.save` adapters, so scopes never mix.
Topics and replies are length- and count-capped; invalid scopes, boards
and empty posts are refused.

Chat levels: Whisper `/w`, Say `/s`, Yell `/y`, Cabinet `/c` (only
players at the same cabinet hear it), Room `/r`, Global `/g`. The chat
button sits near the bottom by default; Settings → Chat button moves it
to the top. Chat-log viewing, permanent Cloudflare sync and moderator
block/mute are #31043.
