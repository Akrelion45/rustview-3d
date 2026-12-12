uniform int u_contact;
uniform float u_ground;
uniform float u_scale;
out vec4 frag;
void main(){
    if(u_cutoff>0. && albedo().a<u_cutoff) discard;
    float height=max((v_world.y-u_ground)/u_scale,0.);
    frag=vec4(u_contact==1 ? exp(-height*15.) : 1.);
}
