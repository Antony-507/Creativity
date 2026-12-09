/* Creativity native core: stable C ABI. No exceptions; every fallible call returns cr_status. */
#ifndef CREATIVITY_H
#define CREATIVITY_H
#include <stddef.h>
#include <stdint.h>
#ifdef __cplusplus
extern "C" {
#endif

#define CR_ABI_VERSION 1u

typedef enum cr_status {
    CR_OK = 0,
    CR_ERR_NULL = 1,      /* null pointer argument */
    CR_ERR_RANGE = 2,     /* bad size / dimension */
    CR_ERR_ALLOC = 3,     /* out of memory */
    CR_ERR_UNSUPPORTED = 4
} cr_status;

typedef enum cr_impl { CR_IMPL_AUTO = 0, CR_IMPL_SCALAR = 1, CR_IMPL_SSE = 2 } cr_impl;

/* Opaque RGBA float image (linear, premultiplied not assumed). */
typedef struct cr_image cr_image;

uint32_t cr_abi_version(void);
const char *cr_status_str(cr_status s);

cr_status cr_image_create(uint32_t w, uint32_t h, cr_image **out);
void cr_image_destroy(cr_image *img);
cr_status cr_image_info(const cr_image *img, uint32_t *w, uint32_t *h);
float *cr_image_data(cr_image *img); /* w*h*4 floats, NULL on null image */

/* dst[i] = dst[i] + (src[i] - dst[i]) * t, for n floats. */
cr_status cr_lerp_f32(float *dst, const float *src, size_t n, float t, cr_impl impl);
/* Implementation chosen for CR_IMPL_AUTO on this CPU. */
cr_impl cr_lerp_best_impl(void);

cr_status cr_srgb_to_linear(float *v, size_t n);
cr_status cr_linear_to_srgb(float *v, size_t n);
/* Separable box blur on the RGBA image, radius in pixels (clamped edges). */
cr_status cr_image_box_blur(cr_image *img, uint32_t radius);
/* "Over" blend of src (straight alpha) onto dst, same size. */
cr_status cr_image_blend_over(cr_image *dst, const cr_image *src);
/* out = M * (p,1), M column-major 4x4, points xyz packed. */
cr_status cr_transform_points(const float m[16], const float *in, float *out, size_t count);

#ifdef __cplusplus
}
#endif
#endif
