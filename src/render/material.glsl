in vec3 v_world;
in vec4 v_uv;
in vec4 v_color;
uniform int u_maps;
uniform int u_second;
uniform mat3 u_transform[7];
uniform sampler2D u_color;
uniform sampler2D u_opacity;
uniform vec4 u_base;
uniform float u_cutoff;
uniform int u_opacity_channel;
bool has(int i) {return (u_maps&(1<<i))!=0;}
vec2 uv(int i) {
    vec2 p=(u_second&(1<<i))!=0 ? v_uv.zw : v_uv.xy;
    return (u_transform[i]*vec3(p,1.)).xy;
}
vec4 albedo() {
    vec4 c=u_base*v_color;
    if(has(0)) {
        vec4 s=texture(u_color,uv(0));
        c*=vec4(pow(s.rgb,vec3(2.2)),s.a);
    }
    if(has(6)) c.a*=texture(u_opacity,uv(6))[u_opacity_channel];
    return c;
}
