in vec3 v_normal;
in vec4 v_tangent;
out vec4 frag;
uniform sampler2D u_normal;
uniform sampler2D u_roughness;
uniform sampler2D u_metallic;
uniform sampler2D u_ao;
uniform sampler2D u_emissive;
uniform sampler2DShadow u_shadow;
uniform vec3 u_emission;
uniform float u_metal;
uniform float u_rough;
uniform float u_normal_scale;
uniform float u_ao_strength;
uniform int u_rough_channel;
uniform int u_metal_channel;
uniform int u_unlit;
uniform float u_point_size;
uniform int u_mode;
uniform int u_shadows;
uniform int u_flip;
uniform int u_ortho;
uniform mat4 u_light_vp;
uniform vec3 u_light;
uniform vec3 u_eye;
uniform vec3 u_dir;
uniform float u_exposure;
uniform float u_highlight;
uniform float u_scale;

vec3 mappedNormal(vec3 n) {
    if(!has(1)) return n;
    vec2 tc=uv(1);
    vec3 tangent,bitangent;
    if(abs(v_tangent.w)>.5 && dot(v_tangent.xyz,v_tangent.xyz)>1e-16) {
        tangent=normalize(v_tangent.xyz-n*dot(n,v_tangent.xyz));
        bitangent=normalize(cross(n,tangent))*v_tangent.w;
    } else {
        vec3 dx=dFdx(v_world),dy=dFdy(v_world);
        vec2 tx=dFdx(tc),ty=dFdy(tc);
        float det=tx.x*ty.y-tx.y*ty.x;
        if(abs(det)<1e-18) return n;
        vec3 t=(dx*ty.y-dy*tx.y)*sign(det);
        vec3 b=(dy*tx.x-dx*ty.x)*sign(det);
        t-=n*dot(n,t);
        if(dot(t,t)<1e-28) return n;
        tangent=normalize(t);
        bitangent=normalize(cross(n,tangent))*sign(dot(cross(n,tangent),b));
    }
    vec3 v=texture(u_normal,tc).xyz*2.-1.;
    v.xy*=u_normal_scale;
    if(u_flip==1) v.y=-v.y;
    return normalize(mat3(tangent,bitangent,n)*v);
}

float visibility(vec3 n) {
    if(u_shadows==0) return 1.;
    float slope=1.-clamp(dot(n,u_light),0.,1.);
    vec3 st=(u_light_vp*vec4(v_world+n*(.0035*u_scale*slope),1.)).xyz*.5+.5;
    if(any(lessThan(st,vec3(0.))) || any(greaterThan(st,vec3(1.)))) return 1.;
    float bias=.00038+.00058*slope;
    float result=0.;
    for(int i=0;i<16;i++){
        float a=float(i)*2.39996;
        vec2 uv=st.xy+vec2(cos(a),sin(a))*sqrt(float(i)+.5)*(.62/1536.);
        result+=texture(u_shadow,vec3(uv,st.z-bias));
    }
    return result*.0625;
}

// Broad panels of a procedural photographic studio, evaluated in reflection space.
vec3 studio(vec3 r,float rough){
    float wide=rough*rough;
    float sky=smoothstep(-.30,.72,r.y);
    vec3 env=mix(vec3(.18,.172,.17),vec3(.76,.84,1.),sky);
    float band=smoothstep(-.5-wide,-.22+wide,r.y)*(1.-smoothstep(-.18-wide,.1+wide,r.y));
    env*=1.-.6*band;
    vec3 panel=normalize(vec3(-.84,.42,.3));
    float box=smoothstep(.87-.36*wide,.92+.08*wide,dot(r,panel));
    float top=smoothstep(.82-.35*wide,.91+.08*wide,dot(r,normalize(vec3(.65,.6,-.4))));
    return env+(box*vec3(2.4,2.2,2.)+top*vec3(2.1,2.6,3.2))*(1.-.9*wide);
}
vec3 direct(vec3 base,vec3 f0,float rough,float metal,vec3 n,vec3 view,vec3 light,vec3 energy){
    float nl=max(dot(n,light),0.);
    float nv=max(dot(n,view),.001);
    vec3 h=normalize(view+light);
    float nh=max(dot(n,h),0.);
    float vh=max(dot(view,h),0.);
    float a=rough*rough+.028;
    float a2=a*a;
    float d=nh*nh*(a2-1.)+1.;
    float D=a2/(3.14159265*d*d);
    float k=(rough+1.)*(rough+1.)*.125;
    float vis=.25/((nl*(1.-k)+k)*(nv*(1.-k)+k));
    vec3 F=f0+(vec3(1.)-f0)*pow(1.-vh,5.);
    vec3 spec=D*vis*F;
    return (base*(1.-metal)*(1.-F)/3.14159265+spec)*energy*nl;
}
vec3 tonemap(vec3 c){
    // Soft shoulder. Preserve midtones and avoid hard clipping on bright materials.
    c=max(c,vec3(0.));
    vec3 d=max(c-.68,vec3(0.));
    return min(c,.68)+.32*d/(d+.32);
}
vec3 gammaOut(vec3 c) { return pow(max(c,vec3(0.)),vec3(1./2.2)); }

void main(){
    vec4 base=albedo();
    float opacity=u_cutoff<0. ? base.a : 1.;
    if(u_cutoff>0.) {
        float w=max(fwidth(base.a),.05);
        opacity=clamp((base.a-u_cutoff)/w+.5,0.,1.);
        if(opacity<.003) discard;
    }
    if(u_point_size>0.){
        if(length(gl_PointCoord-.5)>.5) discard;
        vec3 c=gammaOut(base.rgb);
        if(u_mode==1) c=vec3(.8,.82,.86);
        if(u_mode==3) c=dot(v_normal,v_normal)>1e-8 ? normalize(v_normal)*.5+.5 : vec3(.5);
        frag=vec4(c,opacity);
        return;
    }
    vec3 geom=normalize(cross(dFdx(v_world),dFdy(v_world)));
    vec3 n=dot(v_normal,v_normal)>1e-8 ? normalize(v_normal) : geom;
    vec3 view=u_ortho==1 ? u_dir : normalize(u_eye-v_world);
    if(u_mode!=1) n=mappedNormal(n);
    if(!gl_FrontFacing) n=-n;
    if(u_mode==4){
        frag=vec4(.37,.87,.96,opacity*.76);
        return;
    }
    if(u_mode==3){
        frag=vec4(n*.5+.5,opacity);
        return;
    }
    if(u_mode==2 || (u_unlit==1 && u_mode==0)){
        frag=vec4(gammaOut(base.rgb),opacity);
        return;
    }
    float rough=u_rough,metal=u_metal,ao=1.;
    vec3 emission=u_emission;
    if(has(2)) rough*=texture(u_roughness,uv(2))[u_rough_channel];
    if(has(3)) metal*=texture(u_metallic,uv(3))[u_metal_channel];
    if(has(4)) ao=mix(1.,texture(u_ao,uv(4)).r,u_ao_strength);
    if(has(5)) emission*=pow(texture(u_emissive,uv(5)).rgb,vec3(2.2));
    if(u_mode==1) {base.rgb=vec3(.58,.615,.68);metal=0.;rough=.62;ao=1.;emission=vec3(0.);}
    rough=clamp(rough,.06,1.);
    metal=clamp(metal,0.,1.);
    vec3 f0=mix(vec3(.04),base.rgb,metal);
    float nv=clamp(dot(n,view),.0,1.);
    vec3 fresnel=f0+(max(vec3(1.-rough),f0)-f0)*pow(1.-nv,5.);
    vec3 diffuse=mix(vec3(.32,.294,.29),vec3(.6,.68,.81),n.y*.5+.5);
    vec3 ambient=base.rgb*diffuse*(1.-metal);
    ambient+=studio(reflect(-view,n),rough)*fresnel*(1.-rough*.62);
    float shadow=visibility(geom);
    vec3 rgb=ambient*ao;
    rgb+=direct(base.rgb,f0,rough,metal,n,view,u_light,vec3(3.35,3.10,2.86))*mix(.18,1.,shadow);
    rgb+=direct(base.rgb,f0,rough,metal,n,view,normalize(vec3(.9,.22,.35)),vec3(.72,.86,1.08));
    rgb+=direct(base.rgb,f0,rough,metal,n,view,normalize(vec3(.4,.6,-.92)),vec3(1.75,2.,2.55));
    rgb+=emission;
    rgb=mix(rgb,rgb*vec3(.68,1.35,1.48)+vec3(.02,.13,.2),u_highlight);
    frag=vec4(gammaOut(tonemap(rgb*u_exposure)),opacity);
}
