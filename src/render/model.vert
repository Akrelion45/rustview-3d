#version 330 core
layout(location=0) in vec3 position;
layout(location=1) in vec3 normal;
layout(location=2) in vec4 uvs;
layout(location=3) in vec4 color;
layout(location=4) in vec4 tangent;
layout(location=5) in uvec2 skin;
uniform mat4 u_world;
uniform float u_point_size;
uniform mat4 u_vp;
uniform sampler2D u_joints;
uniform sampler2D u_weights;
out vec3 v_world;
out vec3 v_normal;
out vec4 v_tangent;
out vec4 v_color;
out vec4 v_uv;

mat4 joint(int index) {
    ivec2 c=ivec2((index % 256)*4,index/256);
    return mat4(texelFetch(u_joints,c,0),texelFetch(u_joints,c+ivec2(1,0),0),
                texelFetch(u_joints,c+ivec2(2,0),0),texelFetch(u_joints,c+ivec2(3,0),0));
}

void main() {
    mat4 m=u_world;
    if (skin.y!=0u) {
        m=mat4(0.0);
        for(uint i=0u;i<skin.y;++i) {
            uint k=skin.x+i;
            vec2 jw=texelFetch(u_weights,ivec2(k%1024u,k/1024u),0).rg;
            m+=joint(int(jw.x))*jw.y;
        }
    }
    v_world=(m*vec4(position,1.)).xyz;
    gl_Position=u_vp*vec4(v_world,1.);
    gl_PointSize=max(u_point_size,1.);
    mat3 a=mat3(m);
    // Adjugate avoids an inverse for singular, zero-scale animation keys.
    mat3 co=mat3(cross(a[1],a[2]),cross(a[2],a[0]),cross(a[0],a[1]));
    float orientation=dot(a[0],co[0])<0. ? -1. : 1.;
    vec3 n=co*normal;
    v_normal=dot(n,n)>1e-32 ? normalize(n)*orientation : vec3(0.);
    v_tangent=vec4(a*tangent.xyz,tangent.w*orientation);
    v_uv=uvs;
    v_color=color;
}
