// Pure WebGL2 Cook-Torrance GGX PBR renderer (zero external libraries, zero CDNs).
// Supports UV Sphere, Rounded Cube, and 2x2 Tiled Plane, 3 analytical studio HDRI rigs,
// real vertex height displacement, 6 view modes, orbit + light rotation.

const FULLSCREEN_VERT = `#version 300 es
precision highp float;
out vec2 v_uv;
void main() {
  vec2 pos = vec2((gl_VertexID << 1) & 2, gl_VertexID & 2);
  v_uv = pos;
  gl_Position = vec4(pos * 2.0 - 1.0, 0.0, 1.0);
}
`;

const BACKDROP_FRAG = `#version 300 es
precision highp float;
precision highp int;
in vec2 v_uv;
uniform vec2 u_resolution;
uniform int u_rig;
uniform int u_geo;
uniform int u_view;
uniform float u_camDist;
out vec4 fragColor;

float hash12(vec2 p) {
  vec3 p3 = fract(vec3(p.xyx) * 0.1031);
  p3 += dot(p3, p3.yzx + 33.33);
  return fract((p3.x + p3.y) * p3.z);
}

void main() {
  vec2 uv = v_uv;
  vec2 aspect = vec2(u_resolution.x / max(u_resolution.y, 1.0), 1.0);
  vec2 p = (uv - vec2(0.5, 0.48)) * aspect;

  vec3 centerCol;
  vec3 edgeCol;
  if (u_rig == 1) {
    centerCol = vec3(0.036, 0.043, 0.056);
    edgeCol = vec3(0.009, 0.011, 0.015);
  } else if (u_rig == 2) {
    centerCol = vec3(0.045, 0.034, 0.025);
    edgeCol = vec3(0.010, 0.008, 0.010);
  } else {
    centerCol = vec3(0.034, 0.038, 0.049);
    edgeCol = vec3(0.007, 0.009, 0.013);
  }

  float r = length(p * vec2(0.88, 1.1));
  vec3 col = mix(centerCol, edgeCol, smoothstep(0.0, 0.92, r));

  // Subtle floor horizon sweep for 3D PBR stage (contact shadow is rendered as a true world-space quad)
  if (u_view == 0 && u_geo != 2) {
    float floorFade = smoothstep(0.40, 0.0, uv.y);
    vec3 floorTint = (u_rig == 2) ? vec3(0.014, 0.010, 0.008) : vec3(0.009, 0.011, 0.016);
    col = mix(col, floorTint, floorFade * 0.52);
  }
  col += vec3(u_camDist * 0.0);

  // Convert linear -> sRGB with gentle triangular dither (prevents darkroom banding)
  vec3 srgb = pow(max(col, vec3(0.0)), vec3(1.0 / 2.2));
  float dither = (hash12(gl_FragCoord.xy) + hash12(gl_FragCoord.xy + 19.19) - 1.0) / 255.0;
  fragColor = vec4(clamp(srgb + dither, 0.0, 1.0), 1.0);
}
`;

const MAP_CARD_FRAG = `#version 300 es
precision highp float;
precision highp int;
in vec2 v_uv;
uniform vec2 u_resolution;
uniform sampler2D u_albedo;
uniform sampler2D u_normal;
uniform sampler2D u_orm;
uniform sampler2D u_height;
uniform int u_view; // 1=albedo, 2=normal, 3=orm, 4=height, 5=seam 2x2
out vec4 fragColor;

vec3 linearToSrgb(vec3 c) {
  c = clamp(c, 0.0, 1.0);
  vec3 lo = c * 12.92;
  vec3 hi = 1.055 * pow(c, vec3(1.0 / 2.4)) - 0.055;
  return mix(lo, hi, step(vec3(0.0031308), c));
}

void main() {
  float minDim = min(u_resolution.x, u_resolution.y);
  float cardPx = minDim * 0.72;
  vec2 px = v_uv * u_resolution;
  vec2 center = u_resolution * 0.5;
  vec2 local = (px - center) / cardPx + 0.5;

  float inside = step(0.0, local.x) * step(local.x, 1.0) * step(0.0, local.y) * step(local.y, 1.0);
  vec2 edgeDist = min(local, 1.0 - local);
  float pxBorder = 1.0 / max(cardPx, 1.0);

  if (inside < 0.5) {
    // Subtle outer crosshair ticks on 2x2 Seam mode to highlight the seamless midpoint
    if (u_view == 5) {
      float tx = abs(local.x - 0.5) < pxBorder * 1.2 ? 1.0 : 0.0;
      float ty = abs(local.y - 0.5) < pxBorder * 1.2 ? 1.0 : 0.0;
      float tickBandX = step(0.0, local.x) * step(local.x, 1.0) *
        step(-0.022, local.y) * step(local.y, 1.022) * (1.0 - step(-0.005, local.y) * step(local.y, 1.005));
      float tickBandY = step(0.0, local.y) * step(local.y, 1.0) *
        step(-0.022, local.x) * step(local.x, 1.022) * (1.0 - step(-0.005, local.x) * step(local.x, 1.005));
      float tick = max(tx * tickBandX, ty * tickBandY);
      if (tick > 0.5) {
        fragColor = vec4(vec3(0.83, 0.65, 0.36), 0.85);
        return;
      }
    }
    // Thin crisp 1px outer frame line
    float outsideNear = step(-pxBorder * 1.5, min(edgeDist.x, edgeDist.y));
    if (outsideNear > 0.5) {
      fragColor = vec4(vec3(0.24, 0.27, 0.33), 0.9);
      return;
    }
    discard;
  }

  vec2 suv = (u_view == 5) ? local * 2.0 : local;
  vec3 outCol;
  if (u_view == 1 || u_view == 5) {
    // u_albedo is SRGB8_ALPHA8 so sample returns linear; encode back to sRGB for faithful 2D inspection
    outCol = linearToSrgb(texture(u_albedo, suv).rgb);
  } else if (u_view == 2) {
    outCol = texture(u_normal, suv).rgb;
  } else if (u_view == 3) {
    outCol = texture(u_orm, suv).rgb;
  } else {
    float h = texture(u_height, suv).r;
    outCol = vec3(h);
  }

  fragColor = vec4(outCol, 1.0);
}
`;

const SHADOW_VERT = `#version 300 es
precision highp float;
precision highp int;
layout(location = 0) in vec3 a_pos;
layout(location = 1) in vec2 a_uv;
uniform mat4 u_mvp;
out vec2 v_local;
void main() {
  v_local = a_uv * 2.0 - 1.0;
  gl_Position = u_mvp * vec4(a_pos, 1.0);
}
`;

const SHADOW_FRAG = `#version 300 es
precision highp float;
precision highp int;
in vec2 v_local;
uniform int u_geo;
uniform float u_lightYaw;
out vec4 fragColor;

void main() {
  vec2 offset = vec2(-sin(u_lightYaw), -cos(u_lightYaw)) * 0.06;
  vec2 p = v_local;
  vec2 pc = p - offset;

  float core = 0.0;
  float penumbra = 0.0;
  float sheen = 0.0;

  if (u_geo == 1) {
    // Soft rounded-square footprint sized to the actual Rounded Cube base (half=0.66 on 3.3 quad => ~0.40)
    vec2 q = abs(p - vec2(0.02, 0.05)) - vec2(0.34);
    float dBox = length(max(q, 0.0)) + min(max(q.x, q.y), 0.0);
    core = exp(-max(dBox + 0.02, 0.0) * 5.2) * smoothstep(0.68, -0.04, dBox) * 0.86;
    vec2 qc = abs(pc - vec2(-0.02, 0.06)) - vec2(0.36);
    float dPen = length(max(qc, 0.0)) + min(max(qc.x, qc.y), 0.0);
    penumbra = exp(-max(dPen, 0.0) * 2.4) * 0.60;
    sheen = exp(-dot(p, p) * 2.2) * 0.06;
  } else if (u_geo == 2) {
    // Wide elongated soft shadow beneath angled Plane 2x2 swatch slab
    vec2 qp = abs(p * vec2(0.88, 1.38)) - vec2(0.32, 0.08);
    float dSlab = length(max(qp, 0.0)) + min(max(qp.x, qp.y), 0.0);
    core = exp(-max(dSlab + 0.04, 0.0) * 7.2) * 0.68;
    penumbra = exp(-max(dSlab, 0.0) * 3.0) * 0.36;
  } else {
    // Tight dark contact core + wider studio penumbra beneath Sphere
    float r2 = dot(p, p);
    float rc2 = dot(pc, pc);
    core = exp(-r2 * 11.5) * 0.76;
    penumbra = exp(-rc2 * 3.2) * 0.42;
    sheen = exp(-r2 * 2.1) * 0.07;
  }

  float edgeFade = smoothstep(1.0, 0.58, length(v_local));
  float alpha = clamp((max(core, penumbra)) * edgeFade, 0.0, 0.90);
  // Subtle dark contact shadow; outer floor ring adds faint tonal grounding
  vec3 shadowCol = vec3(0.0, 0.0, 0.0);
  if (alpha < 0.005 && sheen < 0.005) discard;
  float outA = max(alpha, sheen * edgeFade * 0.45);
  vec3 col = mix(vec3(0.07, 0.08, 0.10), shadowCol, clamp(alpha / max(outA, 1e-4), 0.0, 1.0));
  fragColor = vec4(col, outA);
}
`;

const PBR_VERT = `#version 300 es
precision highp float;
precision highp int;

layout(location = 0) in vec3 a_pos;
layout(location = 1) in vec3 a_norm;
layout(location = 2) in vec4 a_tan;
layout(location = 3) in vec2 a_uv;

uniform mat4 u_mvp;
uniform mat4 u_model;
uniform sampler2D u_height;
uniform float u_dispScale;
uniform vec2 u_uvScale;
uniform int u_geo; // 0=sphere, 1=cube, 2=plane
uniform int u_isSkirt;

out vec3 v_worldPos;
out vec3 v_worldNorm;
out vec4 v_worldTan;
out vec3 v_objPos;
out vec3 v_objNorm;
out vec2 v_uv;

float sampleTriplanarHeight(vec3 p, vec3 n) {
  const float triScale = 0.76;
  vec3 gn = normalize(n);
  vec3 w = pow(abs(gn), vec3(4.0));
  w /= (w.x + w.y + w.z + 1e-5);
  float sx = gn.x >= 0.0 ? 1.0 : -1.0;
  float sy = gn.y >= 0.0 ? 1.0 : -1.0;
  float sz = gn.z >= 0.0 ? 1.0 : -1.0;
  float hx = textureLod(u_height, vec2(-p.z * sx, p.y) * triScale + 0.5, 0.0).r;
  float hy = textureLod(u_height, vec2(p.x, -p.z * sy) * triScale + 0.5, 0.0).r;
  float hz = textureLod(u_height, vec2(p.x * sz, p.y) * triScale + 0.5, 0.0).r;
  return hx * w.x + hy * w.y + hz * w.z;
}

void main() {
  vec2 uv = a_uv * u_uvScale;
  float disp = 0.0;
  if (u_isSkirt == 0 && u_dispScale > 0.0) {
    float h = (u_geo == 1)
      ? (sampleTriplanarHeight(a_pos, a_norm) - 0.5)
      : (textureLod(u_height, uv, 0.0).r - 0.5);

    float dispMask = 1.0;
    if (u_geo == 0) {
      // Smoothly attenuate displacement near sphere poles to prevent UV pinching
      float sinTheta = sqrt(max(0.0, 1.0 - a_norm.y * a_norm.y));
      dispMask = smoothstep(0.0, 0.35, sinTheta);
    }
    disp = h * u_dispScale * dispMask;
  }

  vec3 displaced = a_pos + a_norm * disp;
  vec4 worldPos = u_model * vec4(displaced, 1.0);
  mat3 normalMat = mat3(u_model);

  v_worldPos = worldPos.xyz;
  v_worldNorm = normalize(normalMat * a_norm);
  v_worldTan = vec4(normalize(normalMat * a_tan.xyz), a_tan.w);
  v_objPos = a_pos;
  v_objNorm = normalize(a_norm);
  v_uv = uv;
  gl_Position = u_mvp * vec4(displaced, 1.0);
}
`;

const PBR_FRAG = `#version 300 es
precision highp float;
precision highp int;

in vec3 v_worldPos;
in vec3 v_worldNorm;
in vec4 v_worldTan;
in vec3 v_objPos;
in vec3 v_objNorm;
in vec2 v_uv;

uniform sampler2D u_albedo;
uniform sampler2D u_normal;
uniform sampler2D u_orm;
uniform sampler2D u_height;

uniform vec3 u_camPos;
uniform int u_rig;       // 0=studio, 1=overcast, 2=golden
uniform float u_lightYaw;
uniform float u_lightPitch;
uniform float u_normalScale;
uniform int u_geo;
uniform int u_isSkirt;

out vec4 fragColor;

const float PI = 3.14159265359;

vec3 rotateY(vec3 v, float a) {
  float c = cos(a);
  float s = sin(a);
  return vec3(c * v.x + s * v.z, v.y, -s * v.x + c * v.z);
}

vec3 rotateX(vec3 v, float a) {
  float c = cos(a);
  float s = sin(a);
  return vec3(v.x, c * v.y - s * v.z, s * v.y + c * v.z);
}

vec3 rotateLightDir(vec3 d) {
  return normalize(rotateY(rotateX(d, u_lightPitch), u_lightYaw));
}

float distributionGGX(vec3 N, vec3 H, float roughness) {
  float a = roughness * roughness;
  float a2 = a * a;
  float NdotH = max(dot(N, H), 0.0);
  float NdotH2 = NdotH * NdotH;
  float denom = NdotH2 * (a2 - 1.0) + 1.0;
  return a2 / max(PI * denom * denom, 1e-6);
}

float geometrySchlickGGX(float NdotV, float roughness) {
  float r = roughness + 1.0;
  float k = (r * r) / 8.0;
  return NdotV / max(NdotV * (1.0 - k) + k, 1e-5);
}

float geometrySmith(vec3 N, vec3 V, vec3 L, float roughness) {
  float NdotV = max(dot(N, V), 0.0);
  float NdotL = max(dot(N, L), 0.0);
  return geometrySchlickGGX(NdotV, roughness) * geometrySchlickGGX(NdotL, roughness);
}

vec3 fresnelSchlick(float cosTheta, vec3 F0) {
  return F0 + (1.0 - F0) * pow(clamp(1.0 - cosTheta, 0.0, 1.0), 5.0);
}

vec3 fresnelSchlickRoughness(float cosTheta, vec3 F0, float roughness) {
  return F0 + (max(vec3(1.0 - roughness), F0) - F0) * pow(clamp(1.0 - cosTheta, 0.0, 1.0), 5.0);
}

// Karis 2014 analytical split-sum BRDF approximation
vec2 envBRDFApprox(float NdotV, float roughness) {
  const vec4 c0 = vec4(-1.0, -0.0275, -0.572, 0.022);
  const vec4 c1 = vec4(1.0, 0.0425, 1.04, -0.04);
  vec4 r = roughness * c0 + c1;
  float a004 = min(r.x * r.x, exp2(-9.28 * NdotV)) * r.x + r.y;
  return clamp(vec2(-1.04, 1.04) * a004 + r.zw, 0.0, 1.0);
}

float softbox(vec3 d, vec3 centerDir, vec2 halfAngles, float softness) {
  vec3 c = normalize(centerDir);
  vec3 up = abs(c.y) > 0.9 ? vec3(0.0, 0.0, 1.0) : vec3(0.0, 1.0, 0.0);
  vec3 right = normalize(cross(up, c));
  vec3 top = cross(c, right);
  float z = dot(d, c);
  if (z <= 0.0) return 0.0;
  float ax = abs(dot(d, right));
  float ay = abs(dot(d, top));
  float sx = 1.0 - smoothstep(halfAngles.x, halfAngles.x + softness, ax);
  float sy = 1.0 - smoothstep(halfAngles.y, halfAngles.y + softness, ay);
  return sx * sy * smoothstep(0.0, 0.25, z);
}

// Procedural studio HDRI environment dome with roughness-aware softbox strips
vec3 evalStudioEnv(vec3 dir, float roughness, int rig) {
  // Inverse-rotate sample dir so lighting rig turns cleanly with Shift-drag
  vec3 d = rotateX(rotateY(dir, -u_lightYaw), -u_lightPitch);
  float soft = mix(0.04, 0.58, roughness * roughness);
  float h = clamp(d.y * 0.5 + 0.5, 0.0, 1.0);

  if (rig == 1) {
    // Overcast North — broad neutral sky for inspection
    vec3 sky = mix(vec3(0.14, 0.15, 0.18), vec3(0.56, 0.62, 0.72), pow(h, 0.85));
    float strip = softbox(d, vec3(0.1, 0.85, 0.45), vec2(0.55, 0.35), soft + 0.18);
    float side = softbox(d, vec3(-0.75, 0.35, 0.55), vec2(0.45, 0.45), soft + 0.22);
    float ground = smoothstep(0.48, 0.08, h);
    vec3 env = sky + vec3(0.95, 0.98, 1.05) * strip * 0.85 + vec3(0.65, 0.72, 0.85) * side * 0.35;
    return mix(env, vec3(0.06, 0.065, 0.075), ground * 0.72);
  }

  if (rig == 2) {
    // Golden Hour — dramatic low amber sun vs twilight indigo sky
    vec3 sky = mix(vec3(0.06, 0.07, 0.12), vec3(0.22, 0.30, 0.50), pow(h, 0.9));
    float horizonGlow = exp(-abs(d.y - 0.08) * 5.5) * smoothstep(-0.3, 0.9, dot(normalize(vec3(d.x, 0.0, d.z)), normalize(vec3(0.85, 0.0, 0.52))));
    sky += vec3(1.05, 0.50, 0.20) * horizonGlow * 0.65;
    float sun = softbox(d, vec3(0.86, 0.28, 0.44), vec2(0.14, 0.10), soft + 0.05);
    float rim = softbox(d, vec3(-0.82, 0.35, -0.45), vec2(0.32, 0.25), soft + 0.10);
    float ground = smoothstep(0.47, 0.12, h);
    vec3 env = sky + vec3(2.15, 1.32, 0.68) * sun + vec3(0.34, 0.50, 0.92) * rim * 0.88;
    return mix(env, vec3(0.035, 0.025, 0.022), ground * 0.78);
  }

  // Default: Studio Softbox — sculpted narrow strip reflections (zero harsh square blowout)
  vec3 base = mix(vec3(0.036, 0.041, 0.052), vec3(0.22, 0.25, 0.31), pow(h, 1.18));
  float horizonBand = exp(-abs(d.y - 0.04) * 9.0) * 0.16;
  base += vec3(0.24, 0.27, 0.34) * horizonBand;
  float keyBox = softbox(d, vec3(0.72, 0.52, 0.46), vec2(0.16, 0.28), soft + 0.08);
  float topStrip = softbox(d, vec3(-0.08, 0.90, 0.28), vec2(0.48, 0.09), soft + 0.07);
  float rimStrip = softbox(d, vec3(-0.82, 0.34, -0.46), vec2(0.14, 0.44), soft + 0.08);
  float fillBox = softbox(d, vec3(-0.66, 0.18, 0.72), vec2(0.28, 0.22), soft + 0.20);
  vec3 env = base
    + vec3(1.18, 1.10, 0.98) * keyBox
    + vec3(0.95, 1.02, 1.16) * topStrip
    + vec3(0.78, 0.96, 1.28) * rimStrip
    + vec3(0.26, 0.31, 0.40) * fillBox;
  float floorMask = smoothstep(0.47, 0.18, h);
  return mix(env, vec3(0.020, 0.022, 0.028), floorMask * 0.82);
}

vec3 evalDirectLight(vec3 L, vec3 color, vec3 N, vec3 V, vec3 albedo, float roughness, float metallic, vec3 F0) {
  float NdotL = max(dot(N, L), 0.0);
  if (NdotL <= 0.0) return vec3(0.0);
  vec3 H = normalize(V + L);
  float NDF = distributionGGX(N, H, roughness);
  float G = geometrySmith(N, V, L, roughness);
  vec3 F = fresnelSchlick(max(dot(H, V), 0.0), F0);

  vec3 spec = (NDF * G * F) / max(4.0 * max(dot(N, V), 0.0) * NdotL, 1e-4);
  // Soft peak radiance roll-off prevents flat pure-white blobs on ultra-smooth metals
  spec = min(spec, vec3(3.4));
  vec3 kD = (vec3(1.0) - F) * (1.0 - metallic);
  return (kD * albedo / PI + spec) * color * NdotL;
}

vec3 acesToneMap(vec3 x) {
  const float a = 2.51;
  const float b = 0.03;
  const float c = 2.43;
  const float d = 0.59;
  const float e = 0.14;
  return clamp((x * (a * x + b)) / (x * (c * x + d) + e), 0.0, 1.0);
}

vec3 linearToSrgb(vec3 c) {
  c = clamp(c, 0.0, 1.0);
  vec3 lo = c * 12.92;
  vec3 hi = 1.055 * pow(c, vec3(1.0 / 2.4)) - 0.055;
  return mix(lo, hi, step(vec3(0.0031308), c));
}

void main() {
  vec3 albedo;
  float ao;
  float roughness;
  float metallic;
  vec3 N;
  vec3 nGeo = normalize(v_worldNorm);

  if (u_isSkirt == 1) {
    // Tactile matte anodized charcoal slab body beneath Plane 2x2
    albedo = vec3(0.095, 0.105, 0.122);
    ao = 0.92;
    roughness = 0.48;
    metallic = 0.30;
    N = nGeo;
  } else if (u_geo == 1) {
    // Smooth continuous Whiteout/UDN world-space triplanar mapping (zero bevel creases)
    const float triScale = 0.76;
    vec3 gnObj = normalize(v_objNorm);
    vec3 p = v_objPos;
    vec3 w = pow(abs(gnObj), vec3(4.0));
    w /= (w.x + w.y + w.z + 1e-5);

    float sx = gnObj.x >= 0.0 ? 1.0 : -1.0;
    float sy = gnObj.y >= 0.0 ? 1.0 : -1.0;
    float sz = gnObj.z >= 0.0 ? 1.0 : -1.0;

    vec2 uvX = vec2(-p.z * sx, p.y) * triScale + 0.5;
    vec2 uvY = vec2(p.x, -p.z * sy) * triScale + 0.5;
    vec2 uvZ = vec2(p.x * sz, p.y) * triScale + 0.5;

    albedo = texture(u_albedo, uvX).rgb * w.x
           + texture(u_albedo, uvY).rgb * w.y
           + texture(u_albedo, uvZ).rgb * w.z;

    vec3 orm = texture(u_orm, uvX).rgb * w.x
             + texture(u_orm, uvY).rgb * w.y
             + texture(u_orm, uvZ).rgb * w.z;
    ao = clamp(orm.r, 0.04, 1.0);
    roughness = clamp(orm.g, 0.055, 1.0);
    metallic = clamp(orm.b, 0.0, 1.0);

    vec3 nX = texture(u_normal, uvX).rgb * 2.0 - 1.0;
    vec3 nY = texture(u_normal, uvY).rgb * 2.0 - 1.0;
    vec3 nZ = texture(u_normal, uvZ).rgb * 2.0 - 1.0;
    nX.xy *= u_normalScale;
    nY.xy *= u_normalScale;
    nZ.xy *= u_normalScale;

    vec3 pertX = vec3(0.0, nX.y, -nX.x * sx);
    vec3 pertY = vec3(nY.x, 0.0, -nY.y * sy);
    vec3 pertZ = vec3(nZ.x * sz, nZ.y, 0.0);
    vec3 pert = pertX * w.x + pertY * w.y + pertZ * w.z;
    vec3 pertTan = pert - gnObj * dot(pert, gnObj);
    N = normalize(gnObj + pertTan);
  } else {
    albedo = texture(u_albedo, v_uv).rgb;
    vec3 orm = texture(u_orm, v_uv).rgb;
    ao = clamp(orm.r, 0.04, 1.0);
    roughness = clamp(orm.g, 0.055, 1.0);
    metallic = clamp(orm.b, 0.0, 1.0);

    // Tangent-space normal mapping (OpenGL +Y convention from matforge WASM)
    vec3 tVec = v_worldTan.xyz - nGeo * dot(nGeo, v_worldTan.xyz);
    float tLen = length(tVec);
    vec3 T = tLen > 1e-4 ? tVec / tLen : vec3(1.0, 0.0, 0.0);
    vec3 B = normalize(cross(nGeo, T)) * v_worldTan.w;
    vec3 nTS = texture(u_normal, v_uv).rgb * 2.0 - 1.0;
    nTS.xy *= u_normalScale;
    N = normalize(T * nTS.x + B * nTS.y + nGeo * max(nTS.z, 0.15));
  }

  // Analytic screen-space normal-variance specular AA (curbs jagged highlights & ridge shimmer)
  vec3 dNdx = dFdx(N);
  vec3 dNdy = dFdy(N);
  float variance = clamp(0.62 * (dot(dNdx, dNdx) + dot(dNdy, dNdy)), 0.0, 0.30);
  float roughAA = sqrt(clamp(roughness * roughness + variance, 0.0042, 1.0));

  vec3 V = normalize(u_camPos - v_worldPos);
  float NdotV = max(dot(N, V), 1e-4);

  vec3 F0 = mix(vec3(0.04), albedo, metallic);

  // Direct studio lighting rig (3 lights: Key + Fill + Rim)
  vec3 lKeyDir;
  vec3 lKeyCol;
  vec3 lFillDir;
  vec3 lFillCol;
  vec3 lRimDir;
  vec3 lRimCol;
  float envStrength;

  if (u_rig == 1) {
    lKeyDir = rotateLightDir(vec3(0.32, 0.78, 0.54));
    lKeyCol = vec3(1.38, 1.45, 1.58);
    lFillDir = rotateLightDir(vec3(-0.72, 0.34, 0.60));
    lFillCol = vec3(0.56, 0.64, 0.76);
    lRimDir = rotateLightDir(vec3(-0.25, 0.55, -0.80));
    lRimCol = vec3(0.72, 0.79, 0.92);
    envStrength = 1.12;
  } else if (u_rig == 2) {
    lKeyDir = rotateLightDir(vec3(0.84, 0.24, 0.48));
    lKeyCol = vec3(2.45, 1.42, 0.70);
    lFillDir = rotateLightDir(vec3(-0.68, 0.42, 0.60));
    lFillCol = vec3(0.34, 0.46, 0.74);
    lRimDir = rotateLightDir(vec3(-0.76, 0.38, -0.52));
    lRimCol = vec3(0.78, 0.96, 1.40);
    envStrength = 0.80;
  } else {
    lKeyDir = rotateLightDir(vec3(0.64, 0.56, 0.52));
    lKeyCol = vec3(1.36, 1.26, 1.12);
    lFillDir = rotateLightDir(vec3(-0.76, 0.22, 0.61));
    lFillCol = vec3(0.40, 0.48, 0.64);
    lRimDir = rotateLightDir(vec3(-0.56, 0.46, -0.69));
    lRimCol = vec3(0.92, 1.08, 1.38);
    envStrength = 0.82;
  }

  vec3 Lo = vec3(0.0);
  Lo += evalDirectLight(lKeyDir, lKeyCol, N, V, albedo, roughAA, metallic, F0);
  Lo += evalDirectLight(lFillDir, lFillCol, N, V, albedo, roughAA, metallic, F0);
  Lo += evalDirectLight(lRimDir, lRimCol, N, V, albedo, roughAA, metallic, F0);

  // Subtle AO attenuation on direct shadows (keeps deep crevices grounded without killing specular)
  Lo *= mix(1.0, ao, 0.52);

  // Analytical studio IBL with Karis BRDF + multi-scatter energy compensation
  vec3 R = reflect(-V, N);
  vec3 envSpec = evalStudioEnv(R, roughAA, u_rig);
  vec3 envDiff = evalStudioEnv(N, 0.95, u_rig);
  vec2 brdf = envBRDFApprox(NdotV, roughAA);
  vec3 Fenv = fresnelSchlickRoughness(NdotV, F0, roughAA);
  float energyComp = 1.0 + (1.0 - (brdf.x + brdf.y)) * 0.55;
  vec3 kD_env = (vec3(1.0) - Fenv) * (1.0 - metallic);

  // Specular occlusion (Lagarde 2014)
  float specAO = clamp(pow(NdotV + ao, exp2(-16.0 * roughAA - 1.0)) - 1.0 + ao, 0.0, 1.0);

  vec3 ibl = (kD_env * albedo * envDiff * 0.78 * ao + envSpec * (F0 * brdf.x + brdf.y) * energyComp * specAO) * envStrength;

  // Gentle velvety micro-sheen on matte dielectrics (fabric, moss, clay)
  float sheenMask = (1.0 - metallic) * smoothstep(0.60, 0.92, roughAA);
  float sheen = pow(clamp(1.0 - NdotV, 0.0, 1.0), 4.0) * sheenMask * 0.14;
  vec3 sheenCol = albedo * sheen * (lKeyCol * 0.35 + vec3(0.45));

  vec3 color = (Lo + ibl + sheenCol) * 0.78;
  if (u_isSkirt == 1) {
    // Subtle darkroom floor bounce + grazing bevel catch keeps machined slab edge readable (~24-38 RGB)
    float skirtRim = pow(clamp(1.0 - NdotV, 0.0, 1.0), 2.2);
    color += vec3(0.011, 0.013, 0.017) + vec3(0.014, 0.017, 0.022) * skirtRim;
  }
  // Soft highlight compression keeps metallic gleams sculpted without flat #FFFFFF clipping
  color = color / (vec3(1.0) + max(color - vec3(1.55), vec3(0.0)) * 0.28);
  color = acesToneMap(color);
  fragColor = vec4(linearToSrgb(color), 1.0);
}
`;

function mat4Identity() {
  return new Float32Array([1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1]);
}

function mat4Perspective(fovRad, aspect, near, far) {
  const f = 1.0 / Math.tan(fovRad * 0.5);
  const nf = 1.0 / (near - far);
  return new Float32Array([
    f / aspect, 0, 0, 0,
    0, f, 0, 0,
    0, 0, (far + near) * nf, -1,
    0, 0, 2 * far * near * nf, 0,
  ]);
}

function mat4LookAt(eye, target, up) {
  let zx = eye[0] - target[0];
  let zy = eye[1] - target[1];
  let zz = eye[2] - target[2];
  let zLen = Math.hypot(zx, zy, zz) || 1;
  zx /= zLen; zy /= zLen; zz /= zLen;

  let xx = up[1] * zz - up[2] * zy;
  let xy = up[2] * zx - up[0] * zz;
  let xz = up[0] * zy - up[1] * zx;
  let xLen = Math.hypot(xx, xy, xz) || 1;
  xx /= xLen; xy /= xLen; xz /= xLen;

  const yx = zy * xz - zz * xy;
  const yy = zz * xx - zx * xz;
  const yz = zx * xy - zy * xx;

  return new Float32Array([
    xx, yx, zx, 0,
    xy, yy, zy, 0,
    xz, yz, zz, 0,
    -(xx * eye[0] + xy * eye[1] + xz * eye[2]),
    -(yx * eye[0] + yy * eye[1] + yz * eye[2]),
    -(zx * eye[0] + zy * eye[1] + zz * eye[2]),
    1,
  ]);
}

function mat4Multiply(a, b) {
  const out = new Float32Array(16);
  for (let c = 0; c < 4; c++) {
    for (let r = 0; r < 4; r++) {
      out[c * 4 + r] =
        a[0 * 4 + r] * b[c * 4 + 0] +
        a[1 * 4 + r] * b[c * 4 + 1] +
        a[2 * 4 + r] * b[c * 4 + 2] +
        a[3 * 4 + r] * b[c * 4 + 3];
    }
  }
  return out;
}

function mat4RotateX(angle) {
  const c = Math.cos(angle);
  const s = Math.sin(angle);
  return new Float32Array([
    1, 0, 0, 0,
    0, c, s, 0,
    0, -s, c, 0,
    0, 0, 0, 1,
  ]);
}

function compileShader(gl, type, source) {
  const sh = gl.createShader(type);
  gl.shaderSource(sh, source);
  gl.compileShader(sh);
  if (!gl.getShaderParameter(sh, gl.COMPILE_STATUS)) {
    const info = gl.getShaderInfoLog(sh) || "shader compile error";
    gl.deleteShader(sh);
    throw new Error(info);
  }
  return sh;
}

function linkProgram(gl, vsSrc, fsSrc) {
  const vs = compileShader(gl, gl.VERTEX_SHADER, vsSrc);
  const fs = compileShader(gl, gl.FRAGMENT_SHADER, fsSrc);
  const prog = gl.createProgram();
  gl.attachShader(prog, vs);
  gl.attachShader(prog, fs);
  gl.linkProgram(prog);
  gl.deleteShader(vs);
  gl.deleteShader(fs);
  if (!gl.getProgramParameter(prog, gl.LINK_STATUS)) {
    const info = gl.getProgramInfoLog(prog) || "program link error";
    gl.deleteProgram(prog);
    throw new Error(info);
  }
  return prog;
}

function buildSphere(segU = 96, segV = 72) {
  const verts = [];
  const indices = [];
  const radius = 0.88;
  for (let iy = 0; iy <= segV; iy++) {
    const v = iy / segV;
    const phi = (1.0 - v) * Math.PI; // 0 north (+Y) -> PI south (-Y)
    const sinP = Math.sin(phi);
    const cosP = Math.cos(phi);
    for (let ix = 0; ix <= segU; ix++) {
      const u = ix / segU;
      const theta = (u - 0.5) * Math.PI * 2.0; // faces +Z at u=0.5
      const sinT = Math.sin(theta);
      const cosT = Math.cos(theta);
      const nx = sinP * sinT;
      const ny = cosP;
      const nz = sinP * cosT;
      const tx = cosT;
      const ty = 0.0;
      const tz = -sinT;
      verts.push(nx * radius, ny * radius, nz * radius, nx, ny, nz, tx, ty, tz, 1.0, u, v);
    }
  }
  const stride = segU + 1;
  for (let iy = 0; iy < segV; iy++) {
    for (let ix = 0; ix < segU; ix++) {
      const a = iy * stride + ix;
      const b = a + 1;
      const c = a + stride;
      const d = c + 1;
      // Right-handed outward CCW winding (v increases upward, u increases rightward)
      if (iy > 0) indices.push(b, c, a);
      if (iy < segV - 1) indices.push(b, d, c);
    }
  }
  return { vertices: new Float32Array(verts), indices: new Uint32Array(indices) };
}

function buildRoundedCube(sub = 30) {
  const verts = [];
  const indices = [];
  const half = 0.66;
  const bevel = 0.16;
  const inner = half - bevel;

  const faces = [
    { u: [1, 0, 0], v: [0, 1, 0], n: [0, 0, 1] },   // +Z
    { u: [-1, 0, 0], v: [0, 1, 0], n: [0, 0, -1] }, // -Z
    { u: [0, 0, -1], v: [0, 1, 0], n: [1, 0, 0] },  // +X
    { u: [0, 0, 1], v: [0, 1, 0], n: [-1, 0, 0] },  // -X
    { u: [1, 0, 0], v: [0, 0, -1], n: [0, 1, 0] },  // +Y
    { u: [1, 0, 0], v: [0, 0, 1], n: [0, -1, 0] },  // -Y
  ];

  const stride = sub + 1;
  for (let f = 0; f < 6; f++) {
    const face = faces[f];
    const base = f * stride * stride;
    for (let iy = 0; iy <= sub; iy++) {
      const vt = iy / sub;
      const py = (vt * 2 - 1) * half;
      for (let ix = 0; ix <= sub; ix++) {
        const ut = ix / sub;
        const px = (ut * 2 - 1) * half;

        const rx = face.u[0] * px + face.v[0] * py + face.n[0] * half;
        const ry = face.u[1] * px + face.v[1] * py + face.n[1] * half;
        const rz = face.u[2] * px + face.v[2] * py + face.n[2] * half;

        // Clamp to inner box -> smooth analytical chamfered cube
        const cx = Math.max(-inner, Math.min(inner, rx));
        const cy = Math.max(-inner, Math.min(inner, ry));
        const cz = Math.max(-inner, Math.min(inner, rz));
        let dx = rx - cx;
        let dy = ry - cy;
        let dz = rz - cz;
        const dl = Math.hypot(dx, dy, dz) || 1.0;
        dx /= dl; dy /= dl; dz /= dl;

        const fx = cx + dx * bevel;
        const fy = cy + dy * bevel;
        const fz = cz + dz * bevel;

        // Gram-Schmidt orthonormal tangent along face +U
        const dotUN = face.u[0] * dx + face.u[1] * dy + face.u[2] * dz;
        let tx = face.u[0] - dx * dotUN;
        let ty = face.u[1] - dy * dotUN;
        let tz = face.u[2] - dz * dotUN;
        const tl = Math.hypot(tx, ty, tz) || 1.0;
        tx /= tl; ty /= tl; tz /= tl;

        verts.push(fx, fy, fz, dx, dy, dz, tx, ty, tz, 1.0, ut, vt);
      }
    }
    for (let iy = 0; iy < sub; iy++) {
      for (let ix = 0; ix < sub; ix++) {
        const a = base + iy * stride + ix;
        const b = a + 1;
        const c = a + stride;
        const d = c + 1;
        indices.push(a, b, c, b, d, c);
      }
    }
  }
  return { vertices: new Float32Array(verts), indices: new Uint32Array(indices) };
}

function buildPlane(sub = 64) {
  const verts = [];
  const indices = [];
  const size = 2.05;
  const half = size * 0.5;
  const stride = sub + 1;
  for (let iy = 0; iy <= sub; iy++) {
    const v = iy / sub;
    const y = (v - 0.5) * size;
    for (let ix = 0; ix <= sub; ix++) {
      const u = ix / sub;
      const x = (u - 0.5) * size;
      verts.push(x, y, 0.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 1.0, u, v);
    }
  }
  for (let iy = 0; iy < sub; iy++) {
    for (let ix = 0; ix < sub; ix++) {
      const a = iy * stride + ix;
      const b = a + 1;
      const c = a + stride;
      const d = c + 1;
      indices.push(a, b, c, b, d, c);
    }
  }
  void half;
  return { vertices: new Float32Array(verts), indices: new Uint32Array(indices) };
}

function buildShadowQuad(size = 3.2) {
  const h = size * 0.5;
  // Laid flat in XZ plane at y=0 (translated in model matrix below each geometry)
  const verts = new Float32Array([
    -h, 0, -h, 0, 0,
     h, 0, -h, 1, 0,
     h, 0,  h, 1, 1,
    -h, 0,  h, 0, 1,
  ]);
  const indices = new Uint32Array([0, 2, 1, 0, 3, 2]);
  return { vertices: verts, indices };
}

function buildSlabSkirt(size = 2.05, depth = 0.095) {
  const h = size * 0.5;
  const verts = [];
  const indices = [];
  const pushQuad = (p0, p1, p2, p3, n, t) => {
    const base = verts.length / 12;
    for (const p of [p0, p1, p2, p3]) {
      verts.push(p[0], p[1], p[2], n[0], n[1], n[2], t[0], t[1], t[2], 1.0, 0.0, 0.0);
    }
    indices.push(base, base + 1, base + 2, base, base + 2, base + 3);
  };
  const z0 = -0.002;
  const z1 = -depth;
  // Slightly inset outer skirt edge for a subtle machined bevel feel
  const o = h + 0.014;
  // Back face
  pushQuad([ o, -o, z1], [-o, -o, z1], [-o,  o, z1], [ o,  o, z1], [0, 0, -1], [-1, 0, 0]);
  // Bottom edge (-Y)
  pushQuad([-o, -o, z1], [ o, -o, z1], [ h, -h, z0], [-h, -h, z0], [0, -0.96, 0.28], [1, 0, 0]);
  // Top edge (+Y)
  pushQuad([ o,  o, z1], [-o,  o, z1], [-h,  h, z0], [ h,  h, z0], [0, 0.96, 0.28], [-1, 0, 0]);
  // Left edge (-X)
  pushQuad([-o,  o, z1], [-o, -o, z1], [-h, -h, z0], [-h,  h, z0], [-0.96, 0, 0.28], [0, -1, 0]);
  // Right edge (+X)
  pushQuad([ o, -o, z1], [ o,  o, z1], [ h,  h, z0], [ h, -h, z0], [0.96, 0, 0.28], [0, 1, 0]);
  return { vertices: new Float32Array(verts), indices: new Uint32Array(indices) };
}

function mat4Translate(x, y, z) {
  return new Float32Array([
    1, 0, 0, 0,
    0, 1, 0, 0,
    0, 0, 1, 0,
    x, y, z, 1,
  ]);
}

function uploadShadowMesh(gl, mesh) {
  const vao = gl.createVertexArray();
  gl.bindVertexArray(vao);
  const vbo = gl.createBuffer();
  gl.bindBuffer(gl.ARRAY_BUFFER, vbo);
  gl.bufferData(gl.ARRAY_BUFFER, mesh.vertices, gl.STATIC_DRAW);
  const ebo = gl.createBuffer();
  gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, ebo);
  gl.bufferData(gl.ELEMENT_ARRAY_BUFFER, mesh.indices, gl.STATIC_DRAW);
  const stride = 5 * 4;
  gl.enableVertexAttribArray(0);
  gl.vertexAttribPointer(0, 3, gl.FLOAT, false, stride, 0);
  gl.enableVertexAttribArray(1);
  gl.vertexAttribPointer(1, 2, gl.FLOAT, false, stride, 3 * 4);
  gl.bindVertexArray(null);
  return { vao, count: mesh.indices.length };
}

function uploadMesh(gl, mesh) {
  const vao = gl.createVertexArray();
  gl.bindVertexArray(vao);
  const vbo = gl.createBuffer();
  gl.bindBuffer(gl.ARRAY_BUFFER, vbo);
  gl.bufferData(gl.ARRAY_BUFFER, mesh.vertices, gl.STATIC_DRAW);

  const ebo = gl.createBuffer();
  gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, ebo);
  gl.bufferData(gl.ELEMENT_ARRAY_BUFFER, mesh.indices, gl.STATIC_DRAW);

  const stride = 12 * 4;
  gl.enableVertexAttribArray(0);
  gl.vertexAttribPointer(0, 3, gl.FLOAT, false, stride, 0);
  gl.enableVertexAttribArray(1);
  gl.vertexAttribPointer(1, 3, gl.FLOAT, false, stride, 3 * 4);
  gl.enableVertexAttribArray(2);
  gl.vertexAttribPointer(2, 4, gl.FLOAT, false, stride, 6 * 4);
  gl.enableVertexAttribArray(3);
  gl.vertexAttribPointer(3, 2, gl.FLOAT, false, stride, 10 * 4);

  gl.bindVertexArray(null);
  return { vao, count: mesh.indices.length };
}

export class PbrViewport {
  constructor(canvas) {
    this.canvas = canvas;
    const gl = canvas.getContext("webgl2", {
      antialias: true,
      alpha: false,
      depth: true,
      preserveDrawingBuffer: true,
      powerPreference: "high-performance",
    });
    if (!gl) {
      throw new Error("WebGL2 unavailable");
    }
    this.gl = gl;
    this.hasAniso = gl.getExtension("EXT_texture_filter_anisotropic");

    // Compile shader programs
    this.bgProg = linkProgram(gl, FULLSCREEN_VERT, BACKDROP_FRAG);
    this.cardProg = linkProgram(gl, FULLSCREEN_VERT, MAP_CARD_FRAG);
    this.shadowProg = linkProgram(gl, SHADOW_VERT, SHADOW_FRAG);
    this.pbrProg = linkProgram(gl, PBR_VERT, PBR_FRAG);

    this.emptyVao = gl.createVertexArray();
    this.meshes = [
      uploadMesh(gl, buildSphere(96, 72)),
      uploadMesh(gl, buildRoundedCube(30)),
      uploadMesh(gl, buildPlane(64)),
    ];
    this.slabSkirt = uploadMesh(gl, buildSlabSkirt(2.05, 0.095));
    this.shadowMesh = uploadShadowMesh(gl, buildShadowQuad(3.3));

    // Textures
    this.texAlbedo = this._createTexture();
    this.texNormal = this._createTexture();
    this.texOrm = this._createTexture();
    this.texHeight = this._createTexture();
    this.hasTextures = false;

    // Cache uniform locations
    this.uBg = {
      res: gl.getUniformLocation(this.bgProg, "u_resolution"),
      rig: gl.getUniformLocation(this.bgProg, "u_rig"),
      geo: gl.getUniformLocation(this.bgProg, "u_geo"),
      view: gl.getUniformLocation(this.bgProg, "u_view"),
      camDist: gl.getUniformLocation(this.bgProg, "u_camDist"),
    };
    this.uCard = {
      res: gl.getUniformLocation(this.cardProg, "u_resolution"),
      albedo: gl.getUniformLocation(this.cardProg, "u_albedo"),
      normal: gl.getUniformLocation(this.cardProg, "u_normal"),
      orm: gl.getUniformLocation(this.cardProg, "u_orm"),
      height: gl.getUniformLocation(this.cardProg, "u_height"),
      view: gl.getUniformLocation(this.cardProg, "u_view"),
    };
    this.uShadow = {
      mvp: gl.getUniformLocation(this.shadowProg, "u_mvp"),
      geo: gl.getUniformLocation(this.shadowProg, "u_geo"),
      lightYaw: gl.getUniformLocation(this.shadowProg, "u_lightYaw"),
    };
    this.uPbr = {
      mvp: gl.getUniformLocation(this.pbrProg, "u_mvp"),
      model: gl.getUniformLocation(this.pbrProg, "u_model"),
      albedo: gl.getUniformLocation(this.pbrProg, "u_albedo"),
      normal: gl.getUniformLocation(this.pbrProg, "u_normal"),
      orm: gl.getUniformLocation(this.pbrProg, "u_orm"),
      height: gl.getUniformLocation(this.pbrProg, "u_height"),
      camPos: gl.getUniformLocation(this.pbrProg, "u_camPos"),
      rig: gl.getUniformLocation(this.pbrProg, "u_rig"),
      lightYaw: gl.getUniformLocation(this.pbrProg, "u_lightYaw"),
      lightPitch: gl.getUniformLocation(this.pbrProg, "u_lightPitch"),
      normalScale: gl.getUniformLocation(this.pbrProg, "u_normalScale"),
      dispScale: gl.getUniformLocation(this.pbrProg, "u_dispScale"),
      uvScale: gl.getUniformLocation(this.pbrProg, "u_uvScale"),
      geo: gl.getUniformLocation(this.pbrProg, "u_geo"),
      isSkirt: gl.getUniformLocation(this.pbrProg, "u_isSkirt"),
    };

    // Scene state
    this.geo = 0; // 0=sphere, 1=cube, 2=plane
    this.rig = 0; // 0=studio, 1=overcast, 2=golden
    this.view = 0; // 0=pbr, 1=albedo, 2=normal, 3=orm, 4=height, 5=seam
    this.displace = true;
    this.turntable = false;

    this.yaw = 0.36;
    this.pitch = 0.16;
    this.distance = 3.55;
    this.lightYaw = 0.0;
    this.lightPitch = 0.0;

    this.dragging = false;
    this.dragLight = false;
    this.lastX = 0;
    this.lastY = 0;
    this.dirty = true;
    this.rafId = 0;
    this.lastTime = 0;

    this._bindInput();
    this.resize();
    this._loop(performance.now());
  }

  _createTexture() {
    const gl = this.gl;
    const tex = gl.createTexture();
    gl.bindTexture(gl.TEXTURE_2D, tex);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.REPEAT);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.REPEAT);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR_MIPMAP_LINEAR);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
    if (this.hasAniso) {
      const maxAniso = gl.getParameter(this.hasAniso.MAX_TEXTURE_MAX_ANISOTROPY_EXT) || 4;
      gl.texParameterf(
        gl.TEXTURE_2D,
        this.hasAniso.TEXTURE_MAX_ANISOTROPY_EXT,
        Math.min(8, maxAniso)
      );
    }
    return tex;
  }

  uploadMaps({ width, height, albedoRgba, normalRgba, ormRgba, heightR8 }) {
    const gl = this.gl;
    gl.pixelStorei(gl.UNPACK_FLIP_Y_WEBGL, true);
    gl.pixelStorei(gl.UNPACK_ALIGNMENT, 4);

    gl.bindTexture(gl.TEXTURE_2D, this.texAlbedo);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.SRGB8_ALPHA8, width, height, 0, gl.RGBA, gl.UNSIGNED_BYTE, albedoRgba);
    gl.generateMipmap(gl.TEXTURE_2D);

    gl.bindTexture(gl.TEXTURE_2D, this.texNormal);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA8, width, height, 0, gl.RGBA, gl.UNSIGNED_BYTE, normalRgba);
    gl.generateMipmap(gl.TEXTURE_2D);

    gl.bindTexture(gl.TEXTURE_2D, this.texOrm);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA8, width, height, 0, gl.RGBA, gl.UNSIGNED_BYTE, ormRgba);
    gl.generateMipmap(gl.TEXTURE_2D);

    gl.pixelStorei(gl.UNPACK_ALIGNMENT, 1);
    gl.bindTexture(gl.TEXTURE_2D, this.texHeight);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.R8, width, height, 0, gl.RED, gl.UNSIGNED_BYTE, heightR8);
    gl.generateMipmap(gl.TEXTURE_2D);
    gl.pixelStorei(gl.UNPACK_ALIGNMENT, 4);
    gl.pixelStorei(gl.UNPACK_FLIP_Y_WEBGL, false);

    this.hasTextures = true;
    this.dirty = true;
    this.renderNow();
  }

  setGeometry(name) {
    const map = { sphere: 0, cube: 1, plane: 2 };
    if (!(name in map)) return;
    this.geo = map[name];
    if (this.geo === 0) {
      this.yaw = 0.36;
      this.pitch = 0.16;
      this.distance = 3.55;
    } else if (this.geo === 1) {
      this.yaw = 0.62;
      this.pitch = 0.38;
      this.distance = 3.65;
    } else {
      this.yaw = 0.0;
      this.pitch = 0.0;
      this.distance = 3.72;
    }
    this.dirty = true;
    this.renderNow();
  }

  setRig(name) {
    const map = { studio: 0, overcast: 1, golden: 2 };
    if (!(name in map)) return;
    this.rig = map[name];
    this.dirty = true;
    this.renderNow();
  }

  setView(name) {
    const map = { pbr: 0, albedo: 1, normal: 2, orm: 3, height: 4, seam: 5 };
    if (!(name in map)) return;
    this.view = map[name];
    this.dirty = true;
    this.renderNow();
  }

  setDisplace(enabled) {
    this.displace = Boolean(enabled);
    this.dirty = true;
    this.renderNow();
  }

  setTurntable(enabled) {
    this.turntable = Boolean(enabled);
    this.dirty = true;
  }

  resize() {
    // Supersample at 2x even on 1x software/desktop displays for razor-smooth silhouettes & edges
    const dpr = Math.min(Math.max(window.devicePixelRatio || 1, 2), 2);
    const rect = this.canvas.getBoundingClientRect();
    const w = Math.max(1, Math.round(rect.width * dpr));
    const h = Math.max(1, Math.round(rect.height * dpr));
    if (this.canvas.width !== w || this.canvas.height !== h) {
      this.canvas.width = w;
      this.canvas.height = h;
      this.dirty = true;
    }
  }

  _bindInput() {
    this.canvas.addEventListener("pointerdown", (e) => {
      this.dragging = true;
      this.dragLight = e.shiftKey || e.button === 2;
      this.lastX = e.clientX;
      this.lastY = e.clientY;
      this.canvas.setPointerCapture(e.pointerId);
    });
    this.canvas.addEventListener("pointermove", (e) => {
      if (!this.dragging) return;
      const dx = e.clientX - this.lastX;
      const dy = e.clientY - this.lastY;
      this.lastX = e.clientX;
      this.lastY = e.clientY;
      if (this.dragLight) {
        this.lightYaw += dx * 0.01;
        this.lightPitch = Math.max(-0.85, Math.min(0.85, this.lightPitch + dy * 0.008));
      } else {
        this.yaw -= dx * 0.008;
        this.pitch = Math.max(-1.25, Math.min(1.25, this.pitch + dy * 0.008));
      }
      this.dirty = true;
    });
    const endDrag = () => {
      this.dragging = false;
    };
    this.canvas.addEventListener("pointerup", endDrag);
    this.canvas.addEventListener("pointercancel", endDrag);
    this.canvas.addEventListener("contextmenu", (e) => e.preventDefault());
    this.canvas.addEventListener(
      "wheel",
      (e) => {
        e.preventDefault();
        this.distance = Math.max(1.55, Math.min(5.2, this.distance + e.deltaY * 0.002));
        this.dirty = true;
      },
      { passive: false }
    );
    window.addEventListener("resize", () => {
      this.resize();
      this.renderNow();
    });
  }

  _loop(now) {
    const dt = this.lastTime ? Math.min(0.1, (now - this.lastTime) / 1000) : 0;
    this.lastTime = now;
    if (this.turntable && this.view === 0 && !this.dragging) {
      this.yaw += dt * 0.34;
      this.dirty = true;
    }
    if (this.dirty) {
      this.renderNow();
    }
    this.rafId = requestAnimationFrame((t) => this._loop(t));
  }

  renderNow() {
    this.dirty = false;
    this.resize();
    const gl = this.gl;
    const w = this.canvas.width;
    const h = this.canvas.height;
    gl.viewport(0, 0, w, h);
    gl.clearColor(0.035, 0.043, 0.058, 1.0);
    gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);

    // 1. Studio darkroom backdrop + grounded contact shadow
    gl.disable(gl.DEPTH_TEST);
    gl.disable(gl.CULL_FACE);
    gl.useProgram(this.bgProg);
    gl.bindVertexArray(this.emptyVao);
    gl.uniform2f(this.uBg.res, w, h);
    gl.uniform1i(this.uBg.rig, this.rig);
    gl.uniform1i(this.uBg.geo, this.geo);
    gl.uniform1i(this.uBg.view, this.view);
    gl.uniform1f(this.uBg.camDist, this.distance);
    gl.drawArrays(gl.TRIANGLES, 0, 3);

    if (!this.hasTextures) return;

    // Bind texture units 0..3
    gl.activeTexture(gl.TEXTURE0);
    gl.bindTexture(gl.TEXTURE_2D, this.texAlbedo);
    gl.activeTexture(gl.TEXTURE1);
    gl.bindTexture(gl.TEXTURE_2D, this.texNormal);
    gl.activeTexture(gl.TEXTURE2);
    gl.bindTexture(gl.TEXTURE_2D, this.texOrm);
    gl.activeTexture(gl.TEXTURE3);
    gl.bindTexture(gl.TEXTURE_2D, this.texHeight);

    // 2. 2D Channel inspection or 2x2 Seam mode
    if (this.view !== 0) {
      gl.useProgram(this.cardProg);
      gl.bindVertexArray(this.emptyVao);
      gl.uniform2f(this.uCard.res, w, h);
      gl.uniform1i(this.uCard.albedo, 0);
      gl.uniform1i(this.uCard.normal, 1);
      gl.uniform1i(this.uCard.orm, 2);
      gl.uniform1i(this.uCard.height, 3);
      gl.uniform1i(this.uCard.view, this.view);
      gl.drawArrays(gl.TRIANGLES, 0, 3);
      return;
    }

    // 3. 3D PBR Cook-Torrance GGX pass
    gl.enable(gl.DEPTH_TEST);
    gl.depthFunc(gl.LEQUAL);
    if (this.geo === 2) {
      gl.disable(gl.CULL_FACE);
    } else {
      gl.enable(gl.CULL_FACE);
      gl.cullFace(gl.BACK);
    }

    const aspect = w / Math.max(h, 1);
    const proj = mat4Perspective((42 * Math.PI) / 180, aspect, 0.1, 20.0);
    const camX = this.distance * Math.cos(this.pitch) * Math.sin(this.yaw);
    const camY = this.distance * Math.sin(this.pitch);
    const camZ = this.distance * Math.cos(this.pitch) * Math.cos(this.yaw);
    const viewMat = mat4LookAt([camX, camY, camZ], [0, 0, 0], [0, 1, 0]);
    const model = this.geo === 2 ? mat4RotateX(-0.36) : mat4Identity();
    const mvp = mat4Multiply(proj, mat4Multiply(viewMat, model));

    // 2.5 True world-space grounded contact shadow quad beneath active geometry
    const shadowY = this.geo === 1 ? -0.68 : this.geo === 2 ? -1.04 : -0.90;
    const shadowMvp = mat4Multiply(proj, mat4Multiply(viewMat, mat4Translate(0, shadowY, 0)));
    gl.enable(gl.BLEND);
    gl.blendFunc(gl.SRC_ALPHA, gl.ONE_MINUS_SRC_ALPHA);
    gl.disable(gl.CULL_FACE);
    gl.depthMask(false);
    gl.useProgram(this.shadowProg);
    gl.uniformMatrix4fv(this.uShadow.mvp, false, shadowMvp);
    gl.uniform1i(this.uShadow.geo, this.geo);
    gl.uniform1f(this.uShadow.lightYaw, this.lightYaw);
    gl.bindVertexArray(this.shadowMesh.vao);
    gl.drawElements(gl.TRIANGLES, this.shadowMesh.count, gl.UNSIGNED_INT, 0);
    gl.depthMask(true);
    gl.disable(gl.BLEND);

    if (this.geo === 2) {
      gl.disable(gl.CULL_FACE);
    } else {
      gl.enable(gl.CULL_FACE);
      gl.cullFace(gl.BACK);
    }

    gl.useProgram(this.pbrProg);
    gl.uniformMatrix4fv(this.uPbr.mvp, false, mvp);
    gl.uniformMatrix4fv(this.uPbr.model, false, model);
    gl.uniform1i(this.uPbr.albedo, 0);
    gl.uniform1i(this.uPbr.normal, 1);
    gl.uniform1i(this.uPbr.orm, 2);
    gl.uniform1i(this.uPbr.height, 3);
    gl.uniform3f(this.uPbr.camPos, camX, camY, camZ);
    gl.uniform1i(this.uPbr.rig, this.rig);
    gl.uniform1f(this.uPbr.lightYaw, this.lightYaw);
    gl.uniform1f(this.uPbr.lightPitch, this.lightPitch);
    gl.uniform1f(this.uPbr.normalScale, 1.0);
    gl.uniform1f(
      this.uPbr.dispScale,
      this.displace ? (this.geo === 2 ? 0.022 : 0.036) : 0.0
    );
    if (this.geo === 0) {
      gl.uniform2f(this.uPbr.uvScale, 2.0, 1.0); // isotropic equatorial tiling
    } else if (this.geo === 2) {
      gl.uniform2f(this.uPbr.uvScale, 2.0, 2.0); // 2x2 seam proof plane
    } else {
      gl.uniform2f(this.uPbr.uvScale, 1.0, 1.0);
    }
    gl.uniform1i(this.uPbr.geo, this.geo);
    gl.uniform1i(this.uPbr.isSkirt, 0);

    const mesh = this.meshes[this.geo];
    gl.bindVertexArray(mesh.vao);
    gl.drawElements(gl.TRIANGLES, mesh.count, gl.UNSIGNED_INT, 0);

    // Draw matte anodized charcoal slab body under Plane 2x2
    if (this.geo === 2) {
      gl.enable(gl.CULL_FACE);
      gl.cullFace(gl.BACK);
      gl.uniform1i(this.uPbr.isSkirt, 1);
      gl.bindVertexArray(this.slabSkirt.vao);
      gl.drawElements(gl.TRIANGLES, this.slabSkirt.count, gl.UNSIGNED_INT, 0);
    }

    gl.bindVertexArray(null);
  }

  getError() {
    return this.gl.getError();
  }
}
