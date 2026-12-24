// Super • forums for Super itself and for every cabinet.
//
// Each scope ('super' or a cabinet id) has its own boards, topics and
// replies. Data is kept through the host's profile-scoped local/save
// adapters (the same adapters boards.mjs uses), so a cabinet's forum is
// separate from every other cabinet's and from Super's own forum.
// Chat-log sync to Cloudflare and moderation are tracked separately
// (#31043); this module is the working forum surface.
export const SUPER_SCOPE = 'super'
const SCOPE_RE = /^[a-z0-9][a-z0-9-]{0,79}$/
export const MAX_TITLE = 120
export const MAX_BODY = 4000
export const MAX_TOPICS_PER_BOARD = 200
export const MAX_REPLIES_PER_TOPIC = 500

export function validScope(scope) {
  return scope === SUPER_SCOPE || (typeof scope === 'string' && SCOPE_RE.test(scope))
}
export function forumKey(scope) {
  return 'forums/v1/' + scope
}
export function boardsFor(scope) {
  if (scope === SUPER_SCOPE) {
    return Object.freeze([
      Object.freeze({ id: 'announcements', name: 'Announcements' }),
      Object.freeze({ id: 'general', name: 'General' }),
      Object.freeze({ id: 'help', name: 'Help & questions' }),
      Object.freeze({ id: 'ideas', name: 'Ideas' }),
    ])
  }
  return Object.freeze([
    Object.freeze({ id: 'general', name: 'General' }),
    Object.freeze({ id: 'strategy', name: 'Strategy & tips' }),
    Object.freeze({ id: 'bugs', name: 'Bugs & broken mechanics' }),
    Object.freeze({ id: 'scores', name: 'Scores & challenges' }),
  ])
}
const clean = (v, max) => (typeof v === 'string' ? v.trim().slice(0, max) : '')
function validTopic(t) {
  return t && typeof t === 'object' && typeof t.id === 'string' && typeof t.board === 'string' &&
    typeof t.title === 'string' && typeof t.body === 'string' && Array.isArray(t.replies)
}
export function createForums(api, { now = () => Date.now(), idgen } = {}) {
  let seq = 0
  const nextId = idgen || (() => 't' + now().toString(36) + '-' + (++seq).toString(36))
  function load(scope) {
    if (!validScope(scope)) return []
    const rows = api.local(forumKey(scope), [])
    return Array.isArray(rows) ? rows.filter(validTopic) : []
  }
  function store(scope, topics) {
    api.save(forumKey(scope), topics)
    return topics
  }
  return Object.freeze({
    boards: boardsFor,
    listTopics(scope, board = '') {
      const boards = new Set(boardsFor(scope).map(b => b.id))
      return load(scope)
        .filter(t => boards.has(t.board) && (!board || t.board === board))
        .sort((a, b) => (b.at || 0) - (a.at || 0))
    },
    getTopic(scope, id) {
      return load(scope).find(t => t.id === id) || null
    },
    postTopic(scope, { board, title, body, author } = {}) {
      if (!validScope(scope)) return { ok: false, error: 'bad-scope' }
      if (!boardsFor(scope).some(b => b.id === board)) return { ok: false, error: 'bad-board' }
      const t = clean(title, MAX_TITLE), b = clean(body, MAX_BODY)
      if (!t || !b) return { ok: false, error: 'empty' }
      const topics = load(scope)
      if (topics.filter(x => x.board === board).length >= MAX_TOPICS_PER_BOARD) {
        return { ok: false, error: 'board-full' }
      }
      const topic = {
        id: nextId(), board, title: t, body: b,
        author: clean(author, 40) || 'Guest', at: now(), replies: [],
      }
      store(scope, [...topics, topic])
      return { ok: true, topic }
    },
    reply(scope, topicId, { body, author } = {}) {
      if (!validScope(scope)) return { ok: false, error: 'bad-scope' }
      const b = clean(body, MAX_BODY)
      if (!b) return { ok: false, error: 'empty' }
      const topics = load(scope)
      const topic = topics.find(t => t.id === topicId)
      if (!topic) return { ok: false, error: 'not-found' }
      if (topic.replies.length >= MAX_REPLIES_PER_TOPIC) return { ok: false, error: 'topic-full' }
      const post = { id: nextId(), body: b, author: clean(author, 40) || 'Guest', at: now() }
      topic.replies = [...topic.replies, post]
      store(scope, topics)
      return { ok: true, topic, post }
    },
  })
}

// Forum panel: board list -> topic list -> topic with replies + post/reply
// forms. `title` names the scope (e.g. "Super forums", "Rain Driver forums").
export function openForums(api, { scope = SUPER_SCOPE, title = 'Forums', author = '' } = {}) {
  const forums = createForums(api)
  const add = (root, tag, text) => {
    const e = document.createElement(tag); e.textContent = text; root.append(e); return e
  }
  const button = (root, label, fn) => { const e = add(root, 'button', label); e.onclick = fn; return e }
  function showBoards() {
    const root = api.panel(title)
    add(root, 'p', scope === SUPER_SCOPE
      ? 'Forums for Super itself. Every cabinet also has its own forums.'
      : 'This cabinet’s own forums. Super itself has forums in the hotel menu.')
    for (const board of forums.boards(scope)) {
      const count = forums.listTopics(scope, board.id).length
      button(root, board.name + ' (' + count + ')', () => showTopics(board))
    }
  }
  function showTopics(board) {
    const root = api.panel(title + ' · ' + board.name)
    button(root, '← Boards', showBoards)
    const topics = forums.listTopics(scope, board.id)
    if (!topics.length) add(root, 'p', 'No topics yet. Start the first one.')
    for (const t of topics) {
      button(root, t.title + ' — ' + t.author + ' · ' + t.replies.length + ' replies',
        () => showTopic(board, t.id))
    }
    add(root, 'h3', 'New topic')
    const titleInput = add(root, 'input', ''); titleInput.placeholder = 'Title'; titleInput.maxLength = MAX_TITLE
    const bodyInput = add(root, 'textarea', ''); bodyInput.placeholder = 'Message'; bodyInput.maxLength = MAX_BODY
    const error = add(root, 'small', '')
    button(root, 'Post topic', () => {
      const r = forums.postTopic(scope, { board: board.id, title: titleInput.value, body: bodyInput.value, author })
      if (r.ok) showTopic(board, r.topic.id)
      else error.textContent = 'Give the topic a title and a message.'
    })
  }
  function showTopic(board, id) {
    const topic = forums.getTopic(scope, id)
    if (!topic) return showTopics(board)
    const root = api.panel(topic.title)
    button(root, '← ' + board.name, () => showTopics(board))
    add(root, 'p', topic.author + ': ' + topic.body)
    for (const r of topic.replies) add(root, 'p', r.author + ': ' + r.body)
    add(root, 'h3', 'Reply')
    const bodyInput = add(root, 'textarea', ''); bodyInput.placeholder = 'Reply'; bodyInput.maxLength = MAX_BODY
    const error = add(root, 'small', '')
    button(root, 'Post reply', () => {
      const r = forums.reply(scope, id, { body: bodyInput.value, author })
      if (r.ok) showTopic(board, id)
      else error.textContent = 'Write a reply first.'
    })
  }
  showBoards()
}
