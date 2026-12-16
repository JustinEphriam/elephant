#ifndef EL_STD_MATH_RT_H
#define EL_STD_MATH_RT_H

#ifndef EL_RT_FN
#define EL_RT_FN static inline
#endif

#include <math.h>
#include <stdbool.h>

EL_RT_FN double el_std_math_inf(void) {
    return (double)INFINITY;
}

EL_RT_FN double el_std_math_neg_inf(void) {
    return -(double)INFINITY;
}

EL_RT_FN double el_std_math_nan(void) {
    return (double)NAN;
}

EL_RT_FN double el_std_math_sin(double x) { return sin(x); }
EL_RT_FN double el_std_math_cos(double x) { return cos(x); }
EL_RT_FN double el_std_math_tan(double x) { return tan(x); }
EL_RT_FN double el_std_math_asin(double x) { return asin(x); }
EL_RT_FN double el_std_math_acos(double x) { return acos(x); }
EL_RT_FN double el_std_math_atan(double x) { return atan(x); }
EL_RT_FN double el_std_math_atan2(double y, double x) { return atan2(y, x); }
EL_RT_FN double el_std_math_sinh(double x) { return sinh(x); }
EL_RT_FN double el_std_math_cosh(double x) { return cosh(x); }
EL_RT_FN double el_std_math_tanh(double x) { return tanh(x); }
EL_RT_FN double el_std_math_exp(double x) { return exp(x); }
EL_RT_FN double el_std_math_exp2(double x) { return exp2(x); }
EL_RT_FN double el_std_math_ln(double x) { return log(x); }
EL_RT_FN double el_std_math_log2(double x) { return log2(x); }
EL_RT_FN double el_std_math_log10(double x) { return log10(x); }
EL_RT_FN double el_std_math_pow(double x, double y) { return pow(x, y); }
EL_RT_FN double el_std_math_sqrt(double x) { return sqrt(x); }
EL_RT_FN double el_std_math_cbrt(double x) { return cbrt(x); }
EL_RT_FN double el_std_math_hypot(double x, double y) { return hypot(x, y); }
EL_RT_FN double el_std_math_floor(double x) { return floor(x); }
EL_RT_FN double el_std_math_ceil(double x) { return ceil(x); }
EL_RT_FN double el_std_math_round(double x) { return round(x); }
EL_RT_FN double el_std_math_trunc(double x) { return trunc(x); }
EL_RT_FN double el_std_math_fmod(double x, double y) { return fmod(x, y); }
EL_RT_FN double el_std_math_copysign(double x, double y) { return copysign(x, y); }
EL_RT_FN bool el_std_math_is_nan(double x) { return isnan(x) != 0; }
EL_RT_FN bool el_std_math_is_inf(double x) { return isinf(x) != 0; }
EL_RT_FN bool el_std_math_is_finite(double x) { return isfinite(x) != 0; }

#endif
