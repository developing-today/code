// Launchpad doc viewer (#37583): JS mirror of id_search.docview/licenses.
// Permalinks /doc/<repo>/main/<sha>/<path>, dynamic /doc/<repo>/main/<path>,
// GitHub + diff hops, render/code markdown, license sidebar.
const LANG={".py":"python",".rs":"rust",".ts":"typescript",".js":"javascript",
  ".md":"markdown",".toml":"toml",".nix":"nix",".go":"go",".roc":"roc",
  ".json":"json",".sh":"bash",".html":"html"};
export const language=p=>Object.entries(LANG).find(([e])=>p.endsWith(e))?.[1]||"text";
export function parseDoc(url){
  const m=url.match(/^\/doc\/([^/]+\/[^/]+)\/(main\/([0-9a-f]{7,40})|[^/]+)\/(.+)$/);
  if(!m) return null;
  return {repo:m[1],ref:m[3]?"main":m[2],sha:m[3]||null,path:m[4]};
}
export const permalink=r=>r.sha?`/doc/${r.repo}/main/${r.sha}/${r.path}`:`/doc/${r.repo}/${r.ref}/${r.path}`;
export const dynamicMain=r=>`/doc/${r.repo}/main/${r.path}`;
export const github=(r,ref)=>`https://github.com/${r.repo}/blob/${ref||r.sha||r.ref}/${r.path}`;
export const githubDiffMain=r=>`https://github.com/${r.repo}/compare/main...${r.sha||r.ref}`;
export function resolveRelative(cur,href){
  if(/^(https?:|#|mailto:)/.test(href)) return href;
  const [p,frag]=href.split("#");
  const base=cur.path.includes("/")?cur.path.slice(0,cur.path.lastIndexOf("/")):"";
  const parts=(base?base.split("/") :[]).concat(p.split("/")),out=[];
  for(const x of parts){ if(x==="..")out.pop(); else if(x&&x!==".")out.push(x); }
  return permalink({...cur,path:out.join("/")})+(frag?"#"+frag:"");
}
// License sidebar: bullets = AND, commas = OR. Input expr tree like Python:
// ["lic",id] | ["and",[...]] | ["or",[...]]
export function renderExpr(e){
  if(e[0]==="lic")return e[1];
  if(e[0]==="or")return "("+e[1].map(renderExpr).join(" OR ")+")";
  return e[1].map(renderExpr).join(" AND ");
}
export function licenseSidebar(e){
  if(!e)return "";
  const parts=e[0]==="and"?e[1]:[e];
  return parts.map(p=>p[0]==="or"?"• "+p[1].map(renderExpr).join(", "):"• "+renderExpr(p)).join("\n");
}
const esc=s=>s.replace(/[&<>"]/g,c=>({"&":"&amp;","<":"&lt;",">":"&gt;",'"':"&quot;"}[c]));
// Minimal markdown render; relative links stay inside Launchpad at same ref.
export function renderMarkdown(r,text){
  return text.split(/\n{2,}/).map(b=>{
    const h=b.match(/^(#{1,6})\s+(.*)$/s);
    const inline=s=>esc(s).replace(/\[([^\]]+)\]\(([^)]+)\)/g,
      (_,t,u)=>`<a href="${esc(resolveRelative(r,u))}">${t}</a>`)
      .replace(/`([^`]+)`/g,"<code>$1</code>");
    if(h)return `<h${h[1].length}>${inline(h[2])}</h${h[1].length}>`;
    if(b.startsWith("```"))return `<pre class="language-${language(r.path)}"><code>${esc(b.replace(/^```\w*\n?|```$/g,""))}</code></pre>`;
    return `<p>${inline(b)}</p>`;
  }).join("\n");
}
// Full doc view HTML: hops, render/code toggle target, license sidebar, source.
export function docViewHtml(r,{text="",license=null,source=null,view=null}={}){
  const md=/\.(md|markdown)$/.test(r.path), v=view||(md?"render":"code");
  const body=v==="render"&&md?renderMarkdown(r,text)
    :`<pre class="language-${language(r.path)}"><code>${esc(text)}</code></pre>`;
  const hops=[["Permalink",permalink(r)],["Latest main",dynamicMain(r)],
    ["GitHub",github(r)],["GitHub main",github(r,"main")],
    ["Diff from main",permalink(r)+"?view=diff-main"],["Diff on GitHub",githubDiffMain(r)]]
    .map(([t,u])=>`<a href="${esc(u)}">${t}</a>`).join(" · ");
  const toggle=md?`<nav class="doc-toggle"><a href="?view=render">Render</a> <a href="?view=code">Code</a></nav>`:"";
  const side=license?`<aside class="license-sidebar"><h2>Licenses</h2><pre>${esc(licenseSidebar(license))}</pre></aside>`:"";
  const src=source?`<p class="doc-source">Source: <a href="${esc(source)}">${esc(source)}</a></p>`:"";
  return `<article class="docview"><nav class="doc-hops">${hops}</nav>${toggle}${src}<div class="doc-body">${body}</div>${side}</article>`;
}
// Dir view: entries at ref + README + book link.
export function dirViewHtml(repo,ref,path,entries,sha=null){
  const r={repo,ref,sha,path};
  const readme=entries.find(e=>/(^|\/)README/i.test(e));
  const book=entries.find(e=>e.endsWith("book.toml")||e.includes("/book/"));
  const items=[...entries].sort().map(e=>
    `<li><a href="${esc(permalink({repo,ref,sha,path:e}))}">${esc(e)}</a></li>`).join("");
  return `<article class="docview dir"><nav class="doc-hops"><a href="${esc(permalink(r))}">Permalink</a> · <a href="${esc(dynamicMain(r))}">Latest main</a></nav><ul>${items}</ul>`
    +(readme?`<section class="dir-readme" data-readme="${esc(permalink({repo,ref,sha,path:readme}))}"></section>`:"")
    +(book?`<p class="dir-book"><a href="${esc(github({repo,ref,sha,path:book}))}">Book</a></p>`:"")
    +`</article>`;
}
