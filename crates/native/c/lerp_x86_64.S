# void cr_lerp_f32_sse(float *dst, const float *src, size_t n, const float *t)
# dst = dst + (src - dst) * t, 4 floats per step, scalar tail. Same op order as C.
#ifdef _WIN32
#define DST %rcx
#define SRC %rdx
#define N   %r8
#define TP  %r9
#else
#define DST %rdi
#define SRC %rsi
#define N   %rdx
#define TP  %rcx
#endif
    .text
    .globl cr_lerp_f32_sse
cr_lerp_f32_sse:
    movss (TP), %xmm2
    shufps $0, %xmm2, %xmm2
1:  cmp $4, N
    jb 2f
    movups (DST), %xmm0
    movups (SRC), %xmm1
    subps %xmm0, %xmm1
    mulps %xmm2, %xmm1
    addps %xmm1, %xmm0
    movups %xmm0, (DST)
    add $16, DST
    add $16, SRC
    sub $4, N
    jmp 1b
2:  test N, N
    jz 3f
    movss (DST), %xmm0
    movss (SRC), %xmm1
    subss %xmm0, %xmm1
    mulss %xmm2, %xmm1
    addss %xmm1, %xmm0
    movss %xmm0, (DST)
    add $4, DST
    add $4, SRC
    dec N
    jmp 2b
3:  ret
#ifndef _WIN32
    .section .note.GNU-stack,"",@progbits
#endif
