use anchor_lang::prelude::*;
use anchor_spl::token::{self, Mint, Token, TokenAccount, Transfer};
use anchor_spl::associated_token::AssociatedToken;

declare_id!("CoTZMyo9EY786RJxs6e4rUEcuUh5eHzzz4RgLiH6MgA5");

#[program]
pub mod token_vesting {
    use super::*;

    // Instruction 1: Setup vesting schedule
    pub fn initialize_vesting(
        ctx: Context<InitializeVesting>,
        total_amount: u64,
        start_time: i64,
        end_time: i64,
    ) -> Result<()> {
        require!(total_amount > 0, VestingError::ZeroAmount);
        require!(end_time > start_time, VestingError::InvalidTimeRange);
        require!(
            start_time > Clock::get()?.unix_timestamp,
            VestingError::StartTimeInPast
        );

        // Transfer token dari admin ke vault
        let cpi_ctx = CpiContext::new(
            ctx.accounts.token_program.to_account_info(),
            Transfer {
                from: ctx.accounts.admin_token_account.to_account_info(),
                to: ctx.accounts.vault.to_account_info(),
                authority: ctx.accounts.admin.to_account_info(),
            },
        );
        token::transfer(cpi_ctx, total_amount)?;

        // Simpan data vesting
        let vesting = &mut ctx.accounts.vesting_account;
        vesting.admin = ctx.accounts.admin.key();
        vesting.beneficiary = ctx.accounts.beneficiary.key();
        vesting.mint = ctx.accounts.mint.key();
        vesting.total_amount = total_amount;
        vesting.claimed_amount = 0;
        vesting.start_time = start_time;
        vesting.end_time = end_time;
        vesting.revoked = false;
        vesting.bump = ctx.bumps.vesting_account;
        vesting.vault_bump = ctx.bumps.vault;

        msg!("Vesting initialized! Total: {}", total_amount);
        Ok(())
    }

    // Instruction 2: Claim token yang sudah unlock
    pub fn claim(ctx: Context<Claim>) -> Result<()> {
        let vesting = &mut ctx.accounts.vesting_account;
        require!(!vesting.revoked, VestingError::VestingRevoked);

        let now = Clock::get()?.unix_timestamp;
        require!(now > vesting.start_time, VestingError::VestingNotStarted);

        // Hitung berapa yang sudah unlock
        let vested_amount = if now >= vesting.end_time {
            vesting.total_amount
        } else {
            vesting.total_amount
                * (now - vesting.start_time) as u64
                / (vesting.end_time - vesting.start_time) as u64
        };

        let claimable = vested_amount
            .checked_sub(vesting.claimed_amount)
            .ok_or(VestingError::NothingToClaim)?;

        require!(claimable > 0, VestingError::NothingToClaim);

        // Transfer dari vault ke beneficiary
        let seeds = &[
            b"vault",
            vesting.mint.as_ref(),
            vesting.beneficiary.as_ref(),
            &[vesting.vault_bump],
        ];
        let signer_seeds = &[&seeds[..]];

        let cpi_ctx = CpiContext::new_with_signer(
            ctx.accounts.token_program.to_account_info(), 
            Transfer {
                from: ctx.accounts.vault.to_account_info(),
                to: ctx.accounts.beneficiary_token_account.to_account_info(),
                authority: ctx.accounts.vault.to_account_info(),
            }, 
            signer_seeds,
        );
        token::transfer(cpi_ctx, claimable)?;

        vesting.claimed_amount += claimable;
        msg!("Claimed {} tokens!", claimable);
        Ok(())
    }

    // Instruction 3: Revoke vesting
    pub fn revoke(ctx: Context<Revoke>) -> Result<()> {
        let vesting = &mut ctx.accounts.vesting_account;
        require!(!vesting.revoked, VestingError::VestingRevoked);

        // Kembalikan sisa token ke admin
        let remaining = vesting.total_amount
            .checked_sub(vesting.claimed_amount)
            .unwrap_or(0);

        if remaining > 0 {
            let seeds = &[
                b"vault",
                vesting.mint.as_ref(),
                vesting.beneficiary.as_ref(),
                &[vesting.vault_bump],
            ];
            let signer_seeds = &[&seeds[..]];

            let cpi_ctx = CpiContext::new_with_signer(
                ctx.accounts.token_program.to_account_info(), 
                Transfer {
                    from: ctx.accounts.vault.to_account_info(),
                    to: ctx.accounts.admin_token_account.to_account_info(),
                    authority: ctx.accounts.vault.to_account_info(),
                }, 
                signer_seeds,
            );
            token::transfer(cpi_ctx, remaining)?;
        }

        vesting.revoked = true;
        msg!("Vesting revoked! Returned {} tokens to admin", remaining);
        Ok(())
    }
}


// ==== ACCOUNT STRUCTS ====

#[derive(Accounts)]
pub struct InitializeVesting<'info> {
    #[account(
        init,
        payer = admin,
        space = 8 + VestingAccount::INIT_SPACE,
        seeds = [b"vesting", mint.key().as_ref(), beneficiary.key().as_ref()],
        bump
    )]
    pub vesting_account: Account<'info, VestingAccount>,

    #[account(
        init,
        payer = admin,
        token::mint = mint,
        token::authority = vault,
        seeds =  [b"vault", mint.key().as_ref(), beneficiary.key().as_ref()],
        bump
    )]
    pub vault : Account<'info, TokenAccount>,

    #[account(mut)]
    pub admin: Signer<'info>,

    /// CHECK: beneficiary just receives tokens
    pub beneficiary: AccountInfo<'info>,

    pub mint: Account<'info, Mint>,

    #[account(
        mut,
        associated_token::mint = mint,
        associated_token::authority = admin,
    )]
    pub admin_token_account: Account<'info, TokenAccount>,

    pub token_program: Program<'info, Token>,
    pub associated_token_program: Program<'info, AssociatedToken>,
    pub system_program: Program<'info, System>,
}

#[derive(Accounts)]
pub struct Claim<'info> {
    #[account(
        mut,
        seeds = [b"vesting", vesting_account.mint.as_ref(), beneficiary.key().as_ref()],
        bump = vesting_account.bump,
        has_one = beneficiary @ VestingError::Unauthorized,
    )]
    pub vesting_account: Account<'info, VestingAccount>,

     #[account(
        mut,
        seeds = [b"vault", vesting_account.mint.as_ref(), beneficiary.key().as_ref()],
        bump = vesting_account.vault_bump,
    )]
    pub vault: Account<'info, TokenAccount>,

    #[account(
        init_if_needed,
        payer = beneficiary,
        associated_token::mint = mint,
        associated_token::authority = beneficiary,
    )]
    pub beneficiary_token_account: Account<'info, TokenAccount>,

    #[account(mut)]
    pub beneficiary: Signer<'info>,

    pub mint: Account<'info, Mint>,

    pub token_program: Program<'info, Token>,
    pub associated_token_program: Program<'info, AssociatedToken>,
    pub system_program: Program<'info, System>,
}

#[derive(Accounts)]
pub struct Revoke<'info> {
    #[account(
        mut,
        seeds = [b"vesting", vesting_account.mint.as_ref(), vesting_account.beneficiary.as_ref()],
        bump = vesting_account.bump,
        has_one = admin @ VestingError::Unauthorized,
    )]
    pub vesting_account: Account<'info, VestingAccount>,

    #[account(
        mut,
        seeds = [b"vault", vesting_account.mint.as_ref(), vesting_account.beneficiary.as_ref()],
        bump = vesting_account.vault_bump,
    )]
    pub vault: Account<'info, TokenAccount>,

    #[account(mut)]
    pub admin: Signer<'info>,

    #[account(
        mut,
        associated_token::mint = mint,
        associated_token::authority = admin,
    )]
    pub admin_token_account: Account<'info, TokenAccount>,

    pub mint: Account<'info, Mint>,

    pub token_program: Program<'info, Token>,
    pub associated_token_program: Program<'info, AssociatedToken>,
    pub system_program: Program<'info, System>,
}

// ==== DATA STRUCTS ====

#[account]
#[derive(InitSpace)]
pub struct VestingAccount {
    pub admin: Pubkey,
    pub beneficiary: Pubkey,
    pub mint: Pubkey,
    pub total_amount: u64,
    pub claimed_amount: u64,
    pub start_time: i64,
    pub end_time: i64,
    pub revoked: bool,
    pub bump: u8,
    pub vault_bump: u8,
}

// ==== ERRORS ====

#[error_code]
pub enum VestingError {
    #[msg("Amount harus lebih dari 0")]
    ZeroAmount,
    #[msg("End time harus setelah start time")]
    InvalidTimeRange,
    #[msg("Start time tidak boleh di masa lalu")]
    StartTimeInPast,
    #[msg("Vesting belum dimulai")]
    VestingNotStarted,
    #[msg("Tidak ada token yang bisa diklaim")]
    NothingToClaim,
    #[msg("Vesting sudah dibatalkan")]
    VestingRevoked,
    #[msg("Kamu tidak berhak melakukan aksi ini")]
    Unauthorized,
}