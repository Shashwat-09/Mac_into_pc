// What needs no scene. A part of the same cbuffer as in head.hlsl.
cbuffer U : register(b0) { float2 R : packoffset(c0); float T : packoffset(c0.z); float P : packoffset(c6); }
Texture2D<float4> A : register(t0); SamplerState soft : register(s0);
float4 whole(uint i:SV_VertexID):SV_Position{return float4(i==1?3.:-1.,i==2?3.:-1.,0.,1.);}
// From the colours of the scene to those that this screen makes of them. The cube has its first and last points right on 0 and 1.
Texture3D<float4> Cube : register(t5);
float3 on_screen(float3 c){return P>0.?Cube.SampleLevel(soft,saturate(c)*(P-1.)/P+.5/P,0).rgb:c;}
// A picture as it is, or one that goes away over another. T: how much of it is left.
float4 plain(float4 pos:SV_Position):SV_Target{return float4(on_screen(A.SampleLevel(soft,pos.xy/R,0).rgb),T);}
