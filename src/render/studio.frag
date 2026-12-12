#version 330 core
in vec2 v_ndc;
out vec4 frag;
uniform mat4 u_inv_vp;
uniform mat4 u_contact_vp;
uniform mat4 u_light_vp;
uniform float u_ground;
uniform float u_step;
uniform float u_scale;
uniform vec3 u_center;
uniform vec3 u_eye;
uniform sampler2D u_contact;
uniform sampler2DShadow u_shadow;
uniform int u_grid;
uniform int u_shadows;
uniform int u_theme;

vec3 unproject(float z) {
    vec4 p=u_inv_vp*vec4(v_ndc,z,1.);
    return p.xyz/p.w;
}
float grid(vec2 p){
    vec2 w=max(fwidth(p),vec2(.0001));
    vec2 d=abs(fract(p-.5)-.5)/w;
    return (1.-smoothstep(0.,1.,min(d.x,d.y)))*(1.-smoothstep(.15,.55,max(w.x,w.y)));
}
float noise(vec2 p) {return fract(52.982*fract(dot(p,vec2(.06711,.005837))));}
void main(){
    float dist=length(v_ndc*vec2(.84,.72)-vec2(.0,.08));
    float glow=1.-smoothstep(.02,1.34,dist);
    vec3 bg;
    if(u_theme==1) bg=mix(vec3(.64,.68,.73),vec3(.925,.94,.96),glow);
    else if(u_theme==2) bg=vec3(.045,.048,.055);
    else bg=mix(vec3(.092,.106,.14),vec3(.241,.272,.32),glow);
    vec3 near=unproject(-1.);
    vec3 ray=normalize(unproject(.75)-near);
    float t=(u_ground-near.y)/(abs(ray.y)<1e-6 ? -1e-6 : ray.y);
    vec3 pos=near+t*ray;
    vec2 p=pos.xz/u_step;
    float minor=grid(p),major=grid(p*.2);
    if(t>0. && ray.y<-.00001){
        float falloff=exp(-.10*dot(pos.xz-u_center.xz,pos.xz-u_center.xz)/(u_scale*u_scale));
        falloff*=smoothstep(.004,.1,-ray.y);
        if(u_grid==1){
            float g=(minor*.085+major*.10)*falloff;
            bg=mix(bg,u_theme==1 ? vec3(.24,.31,.4) : vec3(.68,.75,.86),g);
        }
        if(u_shadows==1){
            vec2 uv=(u_contact_vp*vec4(pos,1.)).xy*.5+.5;
            if(all(greaterThan(uv,vec2(0.))) && all(lessThan(uv,vec2(1.)))){
                float contact=textureLod(u_contact,uv,2.).r*.31+textureLod(u_contact,uv,3.8).r*.29;
                contact+=(textureLod(u_contact,uv,5.1).r)*.38;
                bg*=1.-min(.7,contact)*.83;
            }
            vec3 st=(u_light_vp*vec4(pos,1.)).xyz*.5+.5;
            if(all(greaterThan(st,vec3(0.))) && all(lessThan(st,vec3(1.)))){
                float shadow=0.;
                for(int i=0;i<16;i++){
                    float a=float(i)*2.39996;
                    vec2 offset=vec2(cos(a),sin(a))*sqrt(float(i)+.5)*.0028;
                    shadow+=1.-texture(u_shadow,vec3(st.xy+offset,st.z-.001));
                }
                bg*=1.-shadow*.009;
            }
        }
    }
    frag=vec4(bg+(noise(gl_FragCoord.xy)-.5)/255.,1.);
}
