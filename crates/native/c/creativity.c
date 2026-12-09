#include "creativity.h"
#include <math.h>
#include <stdlib.h>
#include <string.h>

struct cr_image { uint32_t w, h; float *px; };

uint32_t cr_abi_version(void) { return CR_ABI_VERSION; }

const char *cr_status_str(cr_status s) {
    switch (s) {
    case CR_OK: return "ok";
    case CR_ERR_NULL: return "null pointer";
    case CR_ERR_RANGE: return "out of range";
    case CR_ERR_ALLOC: return "out of memory";
    case CR_ERR_UNSUPPORTED: return "unsupported";
    }
    return "unknown";
}

cr_status cr_image_create(uint32_t w, uint32_t h, cr_image **out) {
    if (!out) return CR_ERR_NULL;
    *out = NULL;
    if (w == 0 || h == 0 || (uint64_t)w * h > (1ull << 28)) return CR_ERR_RANGE;
    cr_image *img = (cr_image *)malloc(sizeof *img);
    if (!img) return CR_ERR_ALLOC;
    img->px = (float *)calloc((size_t)w * h * 4, sizeof(float));
    if (!img->px) { free(img); return CR_ERR_ALLOC; }
    img->w = w; img->h = h; *out = img;
    return CR_OK;
}

void cr_image_destroy(cr_image *img) { if (img) { free(img->px); free(img); } }

cr_status cr_image_info(const cr_image *img, uint32_t *w, uint32_t *h) {
    if (!img || !w || !h) return CR_ERR_NULL;
    *w = img->w; *h = img->h;
    return CR_OK;
}

float *cr_image_data(cr_image *img) { return img ? img->px : NULL; }

static void lerp_scalar(float *d, const float *s, size_t n, float t) {
    for (size_t i = 0; i < n; i++) d[i] = d[i] + (s[i] - d[i]) * t;
}

#ifdef CR_HAVE_ASM
extern void cr_lerp_f32_sse(float *dst, const float *src, size_t n, const float *t);
#endif

cr_impl cr_lerp_best_impl(void) {
#if defined(CR_HAVE_ASM) && (defined(__GNUC__) || defined(__clang__))
    __builtin_cpu_init();
    if (__builtin_cpu_supports("sse2")) return CR_IMPL_SSE;
#endif
    return CR_IMPL_SCALAR;
}

cr_status cr_lerp_f32(float *dst, const float *src, size_t n, float t, cr_impl impl) {
    if (n && (!dst || !src)) return CR_ERR_NULL;
    if (impl == CR_IMPL_AUTO) impl = cr_lerp_best_impl();
    if (impl == CR_IMPL_SSE) {
#ifdef CR_HAVE_ASM
        if (cr_lerp_best_impl() != CR_IMPL_SSE) return CR_ERR_UNSUPPORTED;
        cr_lerp_f32_sse(dst, src, n, &t);
        return CR_OK;
#else
        return CR_ERR_UNSUPPORTED;
#endif
    }
    if (impl != CR_IMPL_SCALAR) return CR_ERR_RANGE;
    lerp_scalar(dst, src, n, t);
    return CR_OK;
}

cr_status cr_srgb_to_linear(float *v, size_t n) {
    if (n && !v) return CR_ERR_NULL;
    for (size_t i = 0; i < n; i++) {
        float c = v[i];
        v[i] = c <= 0.04045f ? c / 12.92f : powf((c + 0.055f) / 1.055f, 2.4f);
    }
    return CR_OK;
}

cr_status cr_linear_to_srgb(float *v, size_t n) {
    if (n && !v) return CR_ERR_NULL;
    for (size_t i = 0; i < n; i++) {
        float c = v[i] < 0.f ? 0.f : v[i];
        v[i] = c <= 0.0031308f ? c * 12.92f : 1.055f * powf(c, 1.f / 2.4f) - 0.055f;
    }
    return CR_OK;
}

/* One blur pass along a line of `len` pixels with given stride (in pixels). */
static void blur_line(const float *in, float *out, uint32_t len, size_t stride, int r) {
    for (uint32_t i = 0; i < len; i++) {
        float acc[4] = {0, 0, 0, 0};
        for (int k = -r; k <= r; k++) {
            long j = (long)i + k;
            if (j < 0) j = 0;
            if (j >= (long)len) j = (long)len - 1;
            const float *p = in + (size_t)j * stride * 4;
            for (int c = 0; c < 4; c++) acc[c] += p[c];
        }
        float *o = out + (size_t)i * stride * 4;
        for (int c = 0; c < 4; c++) o[c] = acc[c] / (float)(2 * r + 1);
    }
}

cr_status cr_image_box_blur(cr_image *img, uint32_t radius) {
    if (!img) return CR_ERR_NULL;
    if (radius == 0) return CR_OK;
    if (radius > 4096) return CR_ERR_RANGE;
    size_t n = (size_t)img->w * img->h * 4;
    float *tmp = (float *)malloc(n * sizeof(float));
    if (!tmp) return CR_ERR_ALLOC;
    for (uint32_t y = 0; y < img->h; y++)
        blur_line(img->px + (size_t)y * img->w * 4, tmp + (size_t)y * img->w * 4, img->w, 1, (int)radius);
    for (uint32_t x = 0; x < img->w; x++)
        blur_line(tmp + (size_t)x * 4, img->px + (size_t)x * 4, img->h, img->w, (int)radius);
    free(tmp);
    return CR_OK;
}

cr_status cr_image_blend_over(cr_image *dst, const cr_image *src) {
    if (!dst || !src) return CR_ERR_NULL;
    if (dst->w != src->w || dst->h != src->h) return CR_ERR_RANGE;
    size_t n = (size_t)dst->w * dst->h;
    for (size_t i = 0; i < n; i++) {
        float *d = dst->px + i * 4;
        const float *s = src->px + i * 4;
        float sa = s[3], da = d[3] * (1.f - sa), oa = sa + da;
        for (int c = 0; c < 3; c++) d[c] = oa > 0.f ? (s[c] * sa + d[c] * da) / oa : 0.f;
        d[3] = oa;
    }
    return CR_OK;
}

cr_status cr_transform_points(const float m[16], const float *in, float *out, size_t count) {
    if (count && (!m || !in || !out)) return CR_ERR_NULL;
    for (size_t i = 0; i < count; i++) {
        float x = in[i * 3], y = in[i * 3 + 1], z = in[i * 3 + 2];
        out[i * 3 + 0] = m[0] * x + m[4] * y + m[8] * z + m[12];
        out[i * 3 + 1] = m[1] * x + m[5] * y + m[9] * z + m[13];
        out[i * 3 + 2] = m[2] * x + m[6] * y + m[10] * z + m[14];
    }
    return CR_OK;
}
