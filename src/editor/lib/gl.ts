// The preview's painter: one picture after another with the same formulas as render.rs (draw_row, mask, sample).
import { BLEND, BLUR, COLOR, MASK, MASK_AT, OPACITY, PIXELATE, SPLIT, UV, VIGNETTE } from "./frame";

const VERTEX = `#version 300 es
in vec2 p; out vec2 at;
void main(){ at = vec2(p.x*.5+.5, .5-p.y*.5); gl_Position = vec4(p,0.,1.); }`;

const FRAGMENT = `#version 300 es
precision highp float;
in vec2 at; out vec4 color;
uniform sampler2D pic; uniform vec3 au, av; uniform float opacity, split, blur, cells, vig, maskAt, picAspect, outAspect;
uniform int maskKind; uniform vec4 m0, m1, m2; uniform vec2 px;
float edge(float d){ return smoothstep(-.02,.02,d); }
float mask(float x, float y){
  float q = maskAt*1.04-.02;
  if(maskKind==1) return edge(q-x);
  if(maskKind==2) return edge(q-(1.-x));
  if(maskKind==3) return edge(q-y);
  if(maskKind==4) return edge(q-(1.-y));
  if(maskKind==5){ vec2 d=vec2((x-.5)*outAspect,y-.5); return edge(q-length(d)/sqrt(outAspect*outAspect*.25+.25)); }
  if(maskKind==6) return edge(q-(x+y)*.5);
  if(maskKind==7) return edge(q-fract(x*12.));
  return 1.;
}
vec4 take(vec2 uv){ return texture(pic, clamp(uv,0.,1.)); }
void main(){
  vec3 h=vec3(at,1.); vec2 uv=vec2(dot(au,h),dot(av,h));
  vec2 d=max(vec2(abs(au.x)*px.x+abs(au.y)*px.y, abs(av.x)*px.x+abs(av.y)*px.y),1e-6);
  vec2 c2=clamp(min(uv,1.-uv)/d+.5,0.,1.);
  float a=opacity*c2.x*c2.y;
  if(maskKind!=0) a*=mask(at.x,at.y);
  if(a<=0.){ color=vec4(0.); return; }
  vec2 q=uv;
  if(cells>.5){ vec2 n=vec2(cells,cells/picAspect); q=(floor(uv*n)+.5)/n; }
  vec4 s;
  if(blur>.0005){
    s=vec4(0.);
    for(int i=0;i<24;i++){ float r=blur*sqrt((float(i)+.5)/24.); float k=float(i)*2.399963; s+=take(q+vec2(r*cos(k)/picAspect,r*sin(k))); }
    s/=24.;
  } else s=take(q);
  if(abs(split)>.00005){ s.r=take(q+vec2(split,0.)).r; s.b=take(q-vec2(split,0.)).b; }
  vec3 c=clamp(vec3(dot(m0,s),dot(m1,s),dot(m2,s)),0.,s.a);
  if(vig>.0005) c*=1.-vig*smoothstep(.35,1.,length(uv-.5)/.7071068);
  color=vec4(c*a, s.a*a);
}`;

export interface Texture {
  tex: WebGLTexture;
  w: number;
  h: number;
}

export class Painter {
  gl: WebGL2RenderingContext;
  private at: Record<string, WebGLUniformLocation | null> = {};

  constructor(public canvas: HTMLCanvasElement) {
    const gl = canvas.getContext("webgl2", { alpha: false, antialias: false, preserveDrawingBuffer: true, premultipliedAlpha: true })!;
    this.gl = gl;
    const make = (type: number, text: string) => {
      const s = gl.createShader(type)!;
      gl.shaderSource(s, text);
      gl.compileShader(s);
      if (!gl.getShaderParameter(s, gl.COMPILE_STATUS)) throw new Error(gl.getShaderInfoLog(s) ?? "shader");
      return s;
    };
    const prog = gl.createProgram()!;
    gl.attachShader(prog, make(gl.VERTEX_SHADER, VERTEX));
    gl.attachShader(prog, make(gl.FRAGMENT_SHADER, FRAGMENT));
    gl.bindAttribLocation(prog, 0, "p");
    gl.linkProgram(prog);
    gl.useProgram(prog);
    for (const n of ["au", "av", "opacity", "split", "blur", "cells", "vig", "maskAt", "picAspect", "outAspect", "maskKind", "m0", "m1", "m2", "px"]) this.at[n] = gl.getUniformLocation(prog, n);
    gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
    gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 3, -1, -1, 3]), gl.STATIC_DRAW);
    gl.enableVertexAttribArray(0);
    gl.vertexAttribPointer(0, 2, gl.FLOAT, false, 0, 0);
    gl.enable(gl.BLEND);
    gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL, true);
    gl.pixelStorei(gl.UNPACK_COLORSPACE_CONVERSION_WEBGL, gl.NONE);
  }

  size(w: number, h: number) {
    if (this.canvas.width !== w || this.canvas.height !== h) {
      this.canvas.width = w;
      this.canvas.height = h;
    }
    this.gl.viewport(0, 0, w, h);
  }

  clear() {
    this.gl.clearColor(0, 0, 0, 1);
    this.gl.clear(this.gl.COLOR_BUFFER_BIT);
  }

  upload(old: Texture | undefined, src: TexImageSource, w: number, h: number): Texture {
    const gl = this.gl;
    const t = old ?? { tex: gl.createTexture()!, w, h };
    gl.bindTexture(gl.TEXTURE_2D, t.tex);
    if (!old) {
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
    }
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, src);
    t.w = w;
    t.h = h;
    return t;
  }

  solid(old: Texture | undefined, color: string): Texture {
    const n = parseInt(color.slice(1), 16);
    const gl = this.gl;
    const t = old ?? { tex: gl.createTexture()!, w: 1, h: 1 };
    gl.bindTexture(gl.TEXTURE_2D, t.tex);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, 1, 1, 0, gl.RGBA, gl.UNSIGNED_BYTE, new Uint8Array([(n >> 16) & 255, (n >> 8) & 255, n & 255, 255]));
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
    return t;
  }

  drop(t: Texture) {
    this.gl.deleteTexture(t.tex);
  }

  draw(t: Texture, r: Float32Array) {
    if (r[OPACITY] <= 0.0005) return;
    const gl = this.gl, u = this.at, w = this.canvas.width, h = this.canvas.height;
    gl.bindTexture(gl.TEXTURE_2D, t.tex);
    gl.uniform3f(u.au, r[UV], r[UV + 1], r[UV + 2]);
    gl.uniform3f(u.av, r[UV + 3], r[UV + 4], r[UV + 5]);
    gl.uniform1f(u.opacity, r[OPACITY]);
    gl.uniform4f(u.m0, r[COLOR], r[COLOR + 1], r[COLOR + 2], r[COLOR + 3]);
    gl.uniform4f(u.m1, r[COLOR + 4], r[COLOR + 5], r[COLOR + 6], r[COLOR + 7]);
    gl.uniform4f(u.m2, r[COLOR + 8], r[COLOR + 9], r[COLOR + 10], r[COLOR + 11]);
    gl.uniform1f(u.split, r[SPLIT]);
    gl.uniform1f(u.blur, r[BLUR]);
    gl.uniform1f(u.cells, r[PIXELATE]);
    gl.uniform1f(u.vig, r[VIGNETTE]);
    gl.uniform1i(u.maskKind, r[MASK]);
    gl.uniform1f(u.maskAt, r[MASK_AT]);
    gl.uniform1f(u.picAspect, t.w / t.h);
    gl.uniform1f(u.outAspect, w / h);
    gl.uniform2f(u.px, 1 / w, 1 / h);
    const b = r[BLEND];
    if (b === 1) gl.blendFunc(gl.ONE, gl.ONE);
    else if (b === 2) gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_COLOR);
    else if (b === 3) gl.blendFunc(gl.DST_COLOR, gl.ONE_MINUS_SRC_ALPHA);
    else gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_ALPHA);
    gl.drawArrays(gl.TRIANGLES, 0, 3);
  }
}
