// One picture of a film, or of a picture that moves. The same cbuffer as in head.hlsl, and what comes after it.
cbuffer U : register(b0) {
  float2 R : packoffset(c0); float T : packoffset(c0.z); float P : packoffset(c6);
  float4 X : packoffset(c7), Y : packoffset(c8);   // from a place on the screen (0 to 1) to one in the texture
  float4 L : packoffset(c9);                       // the part of the texture that is picture: as far as its outer pixels
  float4 M[3] : packoffset(c10);                   // from light and colour to red, green and blue
  float4 N[3] : packoffset(c13);                   // from the colours of the film to ours; N[0].w: 0 none, 1 as sRGB, 2 PQ, 3 HLG
  float K : packoffset(c16);                       // 1: red, green, blue already, times their alpha
}
Texture2D<float4> A : register(t0); Texture2D<float2> B : register(t1); SamplerState soft : register(s0);
Texture3D<float4> Cube : register(t5);
float3 on_screen(float3 c){return P>0.?Cube.SampleLevel(soft,saturate(c)*(P-1.)/P+.5/P,0).rgb:c;}
float3 to_light(float3 c){return c<=.04045?c/12.92:pow((c+.055)/1.055,2.4);}
float3 from_light(float3 c){return c<=.0031308?c*12.92:1.055*pow(max(c,0.),1./2.4)-.055;}
// Films made for brighter screens: white on paper (203 nits) becomes our white less a little, and what is brighter goes softly up to it.
float3 dimmed(float3 c){float m=max(c.r,max(c.g,c.b));return m<=.6?c:c/m*(.6+.4*(1.-exp((.6-m)/.8)));}
float3 pq(float3 c){float3 p=pow(saturate(c),1./78.84375);return pow(max(p-.8359375,0.)/(18.8515625-18.6875*p),1./.1593017578)*10000./203.;}
float3 hlg(float3 c){float3 s=c<=.5?c*c/3.:(exp((c-.55991073)/.17883277)+.28466892)/12.;return s*pow(max(dot(s,float3(.2627,.678,.0593)),1e-5),.2)*1000./203.;}
float4 film(float4 pos:SV_Position):SV_Target{
  float3 s=float3(pos.xy/R,1.);float2 u=clamp(float2(dot(X.xyz,s),dot(Y.xyz,s)),L.xy,L.zw);
  float4 a=A.SampleLevel(soft,u,0);
  if(K>0.)return float4(on_screen(a.rgb),T);
  float4 y=float4(a.r,B.SampleLevel(soft,u,0),1.);
  float3 c=saturate(float3(dot(M[0],y),dot(M[1],y),dot(M[2],y)));
  if(N[0].w>0.){
    c=N[0].w<1.5?to_light(c):N[0].w<2.5?pq(c):hlg(c);
    c=float3(dot(N[0].xyz,c),dot(N[1].xyz,c),dot(N[2].xyz,c));
    c=from_light(N[0].w<1.5?saturate(c):dimmed(max(c,0.)));
  }
  return float4(on_screen(c),T);
}
