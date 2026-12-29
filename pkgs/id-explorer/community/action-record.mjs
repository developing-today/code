// The same byte contract is used by the Worker and by offline readers.
// Do not include wall time or sequence numbers. Retrying a publication must
// yield an identical descriptor, even after a missing blob is hydrated.
import { descriptor, digest } from "../graph/pack.mjs";
import { graphId } from "./discussion.mjs";

const utf8 = new TextEncoder();
export const appVerb = /^app\.[a-z0-9][a-z0-9_.-]{0,62}$/;

export function activity({verb,actor,room,object,target=null,subject=null,replyTo=null,
  quote=null,category=null,image=null,refs=[]}) {
  const value={v:1,verb,actor,room,object,target,subject,replyTo,quote,category,image,refs};
  const bytes=utf8.encode(JSON.stringify(value));
  const file={kind:"file",format:"json",label:"id.public-action/v1",hash:digest(bytes),
    size:bytes.length,sources:[]};
  return {id:descriptor(file),object:file,value,bytes};
}

export function targets(value) {
  return [...new Set([value.object,value.replyTo,value.subject,value.quote,value.image,...value.refs]
    .filter(Boolean))];
}

// Direct edges only. An imported pack may contain a link with a post as its
// source. Such a link is not a statement by the post's author.
export function relations(root,{replyTo,subject,quote,image,category,refs=[]},action) {
  const all=[];
  const edge=(from,relation,to)=>{ if (to) all.push({kind:"link",from,to,relation,note:""}); };
  edge(root,"reply",replyTo);
  edge(root,"comment",subject);
  edge(root,"quote",quote);
  edge(root,"image",image);
  for (const ref of refs) edge(root,"reference",ref);
  if (category) all.push({kind:"property",subject:root,key:"category",value:category});
  if (action) edge(action,"publishes",root);
  return all.map(object=>({id:descriptor(object),object}));
}

export function subjectOf(target) {
  if (!target || graphId.test(target)) return target ?? null;
  const bytes=utf8.encode(target);
  return descriptor({kind:"file",format:"text",label:"Discussion target",hash:digest(bytes),
    size:bytes.length,sources:[]});
}
