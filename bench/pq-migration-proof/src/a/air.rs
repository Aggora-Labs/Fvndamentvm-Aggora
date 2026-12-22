//! [RESEARCH-GRADE] Story 24.2, candidate A: the constraints. Two tables share one LogUp bus: the machine of
//! [`super::program`] and the table of all 16-bit values.

use std::sync::Arc;

use p3_air::{Air, AirBuilder, BaseAir, WindowAccess};
use p3_field::{Field as P3Field, PrimeCharacteristicRing};
use p3_goldilocks::Goldilocks;
use p3_lookup::{Count, InteractionBuilder};
use p3_matrix::dense::RowMajorMatrix;

use super::program::*;
use crate::params::M_E;

const BUS: &str = "range16";
/// Public values: the 16 limbs of the root, then of the nullifier.
pub const PUBLIC_VALUES: usize = 2 * LIMBS;

#[derive(Clone)]
pub enum PqAir {
    Machine { program: Arc<Vec<u64>>, height: usize },
    Range,
}

impl<F: P3Field> BaseAir<F> for PqAir {
    fn width(&self) -> usize {
        match self {
            PqAir::Machine { .. } => WIDTH,
            PqAir::Range => 1,
        }
    }

    fn num_public_values(&self) -> usize {
        match self {
            PqAir::Machine { .. } => PUBLIC_VALUES,
            PqAir::Range => 0,
        }
    }

    fn preprocessed_trace(&self) -> Option<RowMajorMatrix<F>> {
        Some(match self {
            PqAir::Machine { program, height } => {
                let mut values: Vec<F> = program.iter().map(|&v| F::from_u64(v)).collect();
                values.resize(height * PROGRAM_WIDTH, F::ZERO);
                RowMajorMatrix::new(values, PROGRAM_WIDTH)
            },
            PqAir::Range => RowMajorMatrix::new((0..1u64 << 16).map(F::from_u64).collect(), 1),
        })
    }

    fn preprocessed_width(&self) -> usize {
        match self {
            PqAir::Machine { .. } => PROGRAM_WIDTH,
            PqAir::Range => 1,
        }
    }

    fn preprocessed_next_row_columns(&self) -> Vec<usize> {
        vec![]
    }

    /// Only the registers are read on the next row.
    fn main_next_row_columns(&self) -> Vec<usize> {
        match self {
            PqAir::Machine { .. } => (0..REGS * LIMBS).collect(),
            PqAir::Range => vec![],
        }
    }
}

impl<AB> Air<AB> for PqAir
where
    AB: AirBuilder<F = Goldilocks> + InteractionBuilder,
{
    fn eval(&self, builder: &mut AB) {
        match self {
            PqAir::Machine { .. } => machine(builder),
            PqAir::Range => {
                let value: AB::Expr = builder.preprocessed().current_slice()[0].into();
                let multiplicity: AB::Expr = builder.main().current_slice()[0].into();
                builder.push_interaction(BUS, [value], Count::provided(-multiplicity));
            },
        }
    }
}

fn machine<AB: AirBuilder<F = Goldilocks> + InteractionBuilder>(builder: &mut AB) {
    let c = |v: u64| AB::Expr::from(Goldilocks::from_u64(v));
    let (local, next): (Vec<AB::Expr>, Vec<AB::Expr>) = {
        let main = builder.main();
        (
            main.current_slice().iter().map(|&v| v.into()).collect(),
            main.next_slice().iter().map(|&v| v.into()).collect(),
        )
    };
    let p: Vec<AB::Expr> = builder.preprocessed().current_slice().iter().map(|&v| v.into()).collect();
    let public: Vec<AB::Expr> = builder.public_values().iter().map(|&v| v.into()).collect();
    let reg = |i: usize, l: usize| local[i * LIMBS + l].clone();
    let r = |l: usize| local[COL_R + l].clone();
    let bit = local[COL_BIT].clone();
    let sum = |terms: Vec<AB::Expr>| terms.into_iter().fold(c(0), |a, b| a + b);

    // The identity x*y + z - q*p - r, position by position, with signed carries.
    let operand = |t: usize, m: usize, cst: Option<usize>, l: usize| {
        let mut v = p[t].clone() * reg(T, l);
        for i in 0..4 {
            v += p[m + i].clone() * reg(M[i], l);
        }
        if let Some(cst) = cst {
            v += p[cst].clone() * p[C + l].clone();
        }
        v
    };
    let x: Vec<AB::Expr> = (0..LIMBS).map(|l| operand(XT, XM, Some(XC), l)).collect();
    let y: Vec<AB::Expr> = (0..LIMBS).map(|l| operand(YT, YM, Some(YC), l)).collect();
    let z: Vec<AB::Expr> = (0..LIMBS).map(|l| operand(ZT, ZM, None, l)).collect();
    let p_limbs: [u64; LIMBS] = limbs_of(&agc_poseidon2::BN254_FR_MODULUS_BE);
    let carry = |k: usize| local[COL_CLO + k].clone() + local[COL_CHI + k].clone() * c(1 << 16) - c(CARRY_OFFSET as u64);
    for k in 0..=CARRIES {
        let mut term = c(0);
        for i in 0..LIMBS {
            if let Some(j) = k.checked_sub(i).filter(|j| *j < LIMBS) {
                term += x[i].clone() * y[j].clone();
            }
        }
        for i in 0..Q_LIMBS {
            if let Some(j) = k.checked_sub(i).filter(|j| *j < LIMBS) {
                term -= local[COL_Q + i].clone() * c(p_limbs[j]);
            }
        }
        if k < LIMBS {
            term += z[k].clone() - r(k);
        }
        if k > 0 {
            term += carry(k - 1);
        }
        if k < CARRIES {
            term -= carry(k) * c(1 << 16);
        }
        builder.assert_zero(p[F_MUL].clone() * term);
    }

    // Public values.
    for l in 0..LIMBS {
        builder.assert_zero(p[F_ROOT].clone() * (r(l) - public[l].clone()));
        builder.assert_zero(p[F_NF].clone() * (r(l) - public[LIMBS + l].clone()));
    }
    builder.assert_zero(bit.clone() * (bit.clone() - c(1)));

    // The registers of the next row.
    let lin = p[F_LIN].clone();
    let input: Vec<Vec<AB::Expr>> = (0..4)
        .map(|lane| {
            (0..LIMBS)
                .map(|l| {
                    let (m0, t) = (reg(M[0], l), reg(T, l));
                    let swap = p[SWAP].clone() * bit.clone();
                    match lane {
                        0 => p[L0_M0].clone() * m0 + p[L0_T].clone() * t + p[C + l].clone(),
                        1 => {
                            p[L1_M1].clone() * reg(M[1], l)
                                + p[L1_M0].clone() * m0.clone()
                                + p[L1_K].clone() * reg(K, l)
                                + p[L1_N].clone() * reg(N, l)
                                + swap * (t - m0)
                        },
                        2 => {
                            p[L2_M2].clone() * reg(M[2], l)
                                + p[L2_T].clone() * t.clone()
                                + p[L2_N].clone() * reg(N, l)
                                + swap * (m0 - t)
                        },
                        _ => p[L3_M3].clone() * reg(M[3], l) + if l == 4 { p[IV].clone() } else { c(0) },
                    }
                })
                .collect()
        })
        .collect();
    // A LIN row's constant is lane 0's tag; an M_E row has C = 0.
    for l in 0..LIMBS {
        for i in 0..REGS {
            let cur = reg(i, l);
            let mut expected = cur.clone() + p[DST + i].clone() * (r(l) - cur.clone());
            if i < 4 {
                let me = sum((0..4).map(|b| input[b][l].clone() * c(M_E[i][b])).collect());
                expected += lin.clone() * (me - cur.clone());
            }
            if i == T {
                expected += p[F_SUM].clone() * (sum((0..4).map(|j| reg(M[j], l)).collect()) - cur.clone());
            }
            builder.when_transition().assert_zero(next[i * LIMBS + l].clone() - expected);
        }
    }

    // Range checks: r, q and both halves of every carry, on every row.
    for col in COL_R..COL_BIT {
        builder.push_interaction(BUS, [local[col].clone()], 1);
    }
}
