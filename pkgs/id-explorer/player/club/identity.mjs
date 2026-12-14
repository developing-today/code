// Only the immutable account ID supplies the default name and true color.
// Other clients can map the same number to their own accessible palette.
const names=["Sprout","Comet","Otter","Finch","Dawn","Ember","Moth","Clover"];
export const personID=id=>typeof id==="string" && /^u-[0-9a-f]{64}$/.test(id) && id!=="u-"+"0".repeat(64);
export const trueColor=id=>parseInt(id.slice(-6),16);
export const defaultAlias=n=>names[n%names.length]+" "+(n%10000);
export const shortID=id=>id.slice(0,10)+"…"+id.slice(-8);
export const validName=name=>typeof name==="string" && /^[\p{L}\p{N}][\p{L}\p{N} ._-]{0,19}$/u.test(name);
export const validHue=h=>Number.isInteger(h) && h>=0 && h<360;
export const pickedColor=(id,hue,strict)=>!strict && validHue(hue) ? hue : trueColor(id)%360;
export const displayName=(id,alias,pet)=>pet||alias||defaultAlias(trueColor(id));
export const colorCSS=(h,palette)=>"hsl("+h+" "+(palette==="soft"?"54% 76%":palette==="bold"?"94% 58%":"75% 65%")+")";

// The rendering preference belongs to this client, even after an account switch.
const key="id.people.display.v1";
export function colorPolicy() {
  try {
    const data=JSON.parse(localStorage.getItem(key));
    return {strict:data?.strict===true,palette:["soft","bold"].includes(data?.palette)?data.palette:"standard"};
  } catch { return {strict:false,palette:"standard"}; }
}
export function savePolicy(policy) {
  localStorage.setItem(key,JSON.stringify({strict:policy.strict===true,palette:policy.palette}));
  window.dispatchEvent(new Event("id-color-policy"));
}
export const policyKey=key;
