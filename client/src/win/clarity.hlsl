// 三次绘制共用一个覆盖视口的三角形。最后一步用局部纹理坐标，黑边不参与锐化。
struct Vertex {
    float4 position : SV_Position;
    float2 uv : TEXCOORD0;
};

Vertex vs(uint id : SV_VertexID) {
    Vertex v;
    v.uv = float2((id << 1) & 2, id & 2);
    v.position = float4(v.uv * float2(2, -2) + float2(-1, 1), 0, 1);
    return v;
}

Texture2D<float4> picture : register(t0);
Texture2D<float4> weights : register(t1);

float3 readAxis(int2 p, int2 axis, int offset, int last) {
    return picture.Load(int3(p + axis * clamp(offset, 0, last), 0)).rgb;
}

float4 resizeAxis(Vertex v, bool horizontal) {
    uint w, h, count, rows;
    picture.GetDimensions(w, h);
    weights.GetDimensions(count, rows);
    int2 xy = int2(v.position.xy);
    int2 axis = horizontal ? int2(1, 0) : int2(0, 1);
    int dst = horizontal ? xy.x : xy.y;
    int2 fixedCoord = xy - axis * dst;
    int last = int(horizontal ? w : h) - 1;
    float4 head = weights.Load(int3(dst, 0, 0));
    int first = int(head.x);
    float3 rgb = 0;
    [unroll] for (int i = 0; i < 3; ++i)
        rgb += readAxis(fixedCoord, axis, first + i, last) * head[i + 1];
    [loop] for (uint r = 1; r < rows; ++r) {
        float4 coeff = weights.Load(int3(dst, r, 0));
        [unroll] for (int j = 0; j < 4; ++j)
            rgb += readAxis(fixedCoord, axis, first + int(r) * 4 - 1 + j, last) * coeff[j];
    }
    return float4(rgb, 1);
}

float4 resizeX(Vertex v) : SV_Target { return resizeAxis(v, true); }
float4 resizeY(Vertex v) : SV_Target { return resizeAxis(v, false); }

float luma(float3 rgb) { return dot(rgb, float3(0.2126, 0.7152, 0.0722)); }
float atPixel(int2 p) { return luma(picture.Load(int3(p, 0)).rgb); }

// 两档都只改亮度。自适应档按邻域反差降低增益，并限制边缘的过冲。
float4 sharpen(Vertex v, bool adaptive) {
    uint w, h;
    picture.GetDimensions(w, h);
    int2 p = int2(v.uv * float2(w, h));
    float3 rgb = picture.Load(int3(p, 0)).rgb;
    if (p.x <= 0 || p.y <= 0 || p.x >= int(w) - 1 || p.y >= int(h) - 1)
        return float4(rgb, 1);
    float c = luma(rgb);
    float u = atPixel(p + int2(0, -1)), d = atPixel(p + int2(0, 1));
    float l = atPixel(p + int2(-1, 0)), r = atPixel(p + int2(1, 0));
    float corners = atPixel(p + int2(-1, -1)) + atPixel(p + int2(1, -1))
                  + atPixel(p + int2(-1, 1)) + atPixel(p + int2(1, 1));
    float detail = c - (4 * c + 2 * (u + d + l + r) + corners) / 16;
    float delta = detail * (0.85 * 0.45);
    if (adaptive) {
        float lo = min(c, min(min(u, d), min(l, r)));
        float hi = max(c, max(max(u, d), max(l, r)));
        float span = hi - lo;
        float change = detail * 1.85 / (1 + span * (255.0 / 220.0));
        delta = 0.60 * clamp(change, lo - c - span * 0.025, hi - c + span * 0.025);
    }
    return float4(saturate(rgb + delta), 1);
}

float4 lightPS(Vertex v) : SV_Target { return sharpen(v, false); }
float4 adaptivePS(Vertex v) : SV_Target { return sharpen(v, true); }
