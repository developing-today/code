# Super • forums and cabinet chat

Part of #31051. Super itself has forums (Announcements, General,
Help & questions, Ideas), and every cabinet has its own forums
(General, Strategy & tips, Bugs & broken mechanics, Scores & challenges).
The Forums (phpbb) cabinet opens the Super forums; any other cabinet's
panel offers "<cabinet> forums" plus Cabinet chat, and the hotel menu
offers Super forums.

`forums.mjs` scopes data by `SUPER_SCOPE` (`'super'`) or a cabinet id
matching `/^[a-z0-9][a-z0-9-]{0,79}$/` (`validScope`) under storage key
`forums/v1/<scope>` (`forumKey`) through the host's profile-scoped
`api.local`/`api.save` adapters, so scopes never mix. Titles cap at
`MAX_TITLE` (`120`), bodies at `MAX_BODY` (`4000`), topics per board at
`MAX_TOPICS_PER_BOARD` (`200`), and replies per topic at
`MAX_REPLIES_PER_TOPIC` (`500`); invalid scopes, boards and empty posts
are refused.

Chat levels: Whisper `/w`, Say `/s`, Yell `/y`, Cabinet `/c` (only
players at the same cabinet hear it), Room `/r`, Global `/g`. The chat
button sits near the bottom by default; Settings → Chat button moves it
to the top. Chat-log viewing, permanent Cloudflare sync and moderator
block/mute live in [`chat-log.md`](chat-log.md) (`chat-log.mjs`,
#31043 / #31089).
