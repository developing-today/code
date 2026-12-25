#version 300 es
// Nearest-filtered RGBA texture, straight alpha. v_uv is local to the sprite.
precision highp float;
uniform sampler2D u_sprite;
uniform float u_seconds;
uniform float u_hue_radians;
uniform int u_mode; // 0 natural, 1 glint, 2 ripple, 3 ember, 4 nocturne, 5 outline, 6 scanlines, 7 ghost
in vec2 v_uv;
out vec4 fragColor;
vec4 samplePixel(ivec2 p){
    ivec2 size = textureSize(u_sprite, 0);
    if(any(lessThan(p,ivec2(0))) || any(greaterThanEqual(p,size))) return vec4(0.);
    return texelFetch(u_sprite,p,0);
}
void main() {
    ivec2 size = textureSize(u_sprite, 0);
    ivec2 p = ivec2(floor(v_uv * vec2(size)));
    if(u_mode == 2) p.x += int(round(sin(float(p.y)*.55+6.*u_seconds)*float(size.x)*.065));
    vec4 c = samplePixel(p);
    if (c.a == 0.) {
        if(u_mode == 5 && (samplePixel(p+ivec2(1,0)).a + samplePixel(p-ivec2(1,0)).a +
          samplePixel(p+ivec2(0,1)).a + samplePixel(p-ivec2(0,1)).a > 0.)) c=vec4(1.,.87,.54,1.);
        fragColor=c;
        return;
    }
    vec3 a = vec3(.577350269);
    float k = cos(u_hue_radians);
    c.rgb = c.rgb*k + cross(a,c.rgb)*sin(u_hue_radians) + a*dot(a,c.rgb)*(1.-k);
    float l=dot(c.rgb,vec3(.28,.60,.12));
    if(u_mode==1) c.rgb += vec3(.55,.51,.39)*max(0.,1.-abs(v_uv.x+.6*v_uv.y-(fract(u_seconds/1.9)*2.4-.35))/.15);
    if(u_mode==3) c.rgb=vec3(l*1.7+.094,l*.94,l*l*.654);
    if(u_mode==4) c.rgb=vec3(.52*l+.055,.78*l+.055,1.13*l+.165);
    if(u_mode==6 && p.y%2==1) c.rgb*=.6;
    if(u_mode==7) c=vec4(.4*l+.157,l+.235,l+.333,c.a*(.72+.2*sin(u_seconds/.23)));
    fragColor=c;
}
