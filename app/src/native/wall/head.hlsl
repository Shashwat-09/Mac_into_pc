// What all scenes share. A scene is a file with up to three functions; px counts from the lower left corner, in pixels of the layer:
//   geo(px, up)    the land, drawn once per size: normal x and z, distance (-1: none). up: how high a sun must stand to reach it.
//   light(px, at)  all colour and movement, drawn for each key picture at a part of the full size.
//   over(c, px, u) small sharp things on top at full size (stars).
cbuffer U : register(b0) {
  float2 R; float T, D;       // size of the whole layer, time, 1 at night
  float H, Y, Z, W;           // hour, first row of the strip, usual pixels per pixel (the coarse look at the land, stars on a coarse screen), rows of the raw strip
  float2 L; float2 G;         // the rows of the land that are kept: first, count. The size of the layer, for over()
  float4 K[3];                // how much of the second key picture each strip shows
  float P;                    // edge of the cube with the colours of the screen, 0: none
}
Texture2D<float4> A : register(t0); Texture2D<float4> B : register(t1); Texture2D<float> C1 : register(t2); SamplerState soft : register(s0);
uint mixed(float2 p){uint2 q=uint2(int2(p))*uint2(1597334673u,3812015801u);uint n=(q.x^q.y)*1597334673u;n^=n>>15;n*=2246822519u;return n^(n>>13);}
float hash(float2 p){return float(mixed(p)>>8)/16777216.;}
float2 hash2(float2 p){uint n=mixed(p);return float2(n&65535u,n>>16)/32768.-1.;}
float vn(float2 p){float2 i=floor(p),f=p-i;f=f*f*f*(f*(f*6.-15.)+10.);return lerp(lerp(hash(i),hash(i+float2(1,0)),f.x),lerp(hash(i+float2(0,1)),hash(i+1.),f.x),f.y);}
float gn(float2 p){float2 i=floor(p),f=p-i,u=f*f*f*(f*(f*6.-15.)+10.);
return lerp(lerp(dot(hash2(i),f),dot(hash2(i+float2(1,0)),f-float2(1,0)),u.x),lerp(dot(hash2(i+float2(0,1)),f-float2(0,1)),dot(hash2(i+1.),f-1.),u.x),u.y);}
float2 turned(float2 p){return float2(.8*p.x-.6*p.y,.6*p.x+.8*p.y);}
float fbm(float2 p,int n){float a=.5,s=0.;for(int i=0;i<n;i++){s+=a*gn(p);p=turned(p)*2.02+17.;a*=.5;}return s;}
float3 C(int c){float3 v=float3(c>>16&255,c>>8&255,c&255)/255.;return v*(v*(v*.305306+.682171)+.012523);}
float3 dn(int day,int night){return D>.5?C(night):C(day);}
float3 show(float3 c){c=max(c,0.);c=lerp(c,.7+.3*(1.-exp((.7-c)/.3)),step(.7,c));return lerp(12.92*c,1.055*pow(c,1./2.4)-.055,step(.0031308,c));}
/// The land at a pixel of its layer, rows from the top: normal x and z, distance, sun.
float4 land_at(int2 at){
  int y=at.y-int(L.x);
  if(y<0||y>=int(L.y))return float4(0.,0.,-1.,0.);
  float4 n=A.Load(int3(at.x,y,0));
  return float4(n.xy*2.-1.,C1.Load(int3(at.x,y,0)),n.z*.5);
}
bool bare(float2 u){return land_at(int2(u.x*G.x,int(G.y)-1-int(u.y*G.y))).z<0.;}   // no land there; u from the lower left corner
float2 from_below(float2 pos){return float2(pos.x,R.y-pos.y);}
