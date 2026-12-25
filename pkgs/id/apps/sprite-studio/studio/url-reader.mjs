// The editor's own CSP stays same-origin. This worker accepts a single
// user-entered HTTPS address, fetches anonymous bytes and never decodes code.
import {readURL} from '../../../packages/id-sprites/web/assets.mjs';
self.onmessage=async ({data})=>{
  try {
    const bytes=await readURL(data);
    self.postMessage({bytes},[bytes.buffer]);
  } catch (error) {
    self.postMessage({error:error.message || 'Image download failed'});
  } finally {self.close();}
};
