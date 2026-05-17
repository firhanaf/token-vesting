import * as anchor from "@coral-xyz/anchor";
import { Program } from "@coral-xyz/anchor";
import { TokenVesting } from "../target/types/token_vesting";
import { getAssociatedTokenAddress, createMint, mintTo, getOrCreateAssociatedTokenAccount } from "@solana/spl-token";
import { assert } from "chai";

describe("token-vesting", () => {
  const provider = anchor.AnchorProvider.env();
  anchor.setProvider(provider);

  const program = anchor.workspace.TokenVesting as Program<TokenVesting>;
  const admin = provider.wallet as anchor.Wallet;

  // Generate keypairs
  const beneficiary = anchor.web3.Keypair.generate();
  const mintKeypair = anchor.web3.Keypair.generate();

  let adminTokenAccount: anchor.web3.PublicKey;
  let vestingPDA: anchor.web3.PublicKey;
  let vaultPDA: anchor.web3.PublicKey;

  const totalAmount = new anchor.BN(1000 * 10 ** 6); // 1000 tokens

  before(async () => {
    // Fund beneficiary
    await provider.connection.confirmTransaction(
      await provider.connection.requestAirdrop(
        beneficiary.publicKey,
        2 * anchor.web3.LAMPORTS_PER_SOL
      )
    );

    // Create mint
    await createMint(
      provider.connection,
      admin.payer,
      admin.publicKey,
      null,
      6,
      mintKeypair
    );

    // Create admin token account & mint tokens
    const adminATA = await getOrCreateAssociatedTokenAccount(
      provider.connection,
      admin.payer,
      mintKeypair.publicKey,
      admin.publicKey
    );
    adminTokenAccount = adminATA.address;

    await mintTo(
      provider.connection,
      admin.payer,
      mintKeypair.publicKey,
      adminTokenAccount,
      admin.payer,
      totalAmount.toNumber() * 2
    );

    // Derive PDAs
    [vestingPDA] = anchor.web3.PublicKey.findProgramAddressSync(
      [Buffer.from("vesting"), mintKeypair.publicKey.toBuffer(), beneficiary.publicKey.toBuffer()],
      program.programId
    );

    [vaultPDA] = anchor.web3.PublicKey.findProgramAddressSync(
      [Buffer.from("vault"), mintKeypair.publicKey.toBuffer(), beneficiary.publicKey.toBuffer()],
      program.programId
    );
  });

  // Test 1: Initialize vesting
  it("Initialize vesting", async () => {
    const now = Math.floor(Date.now() / 1000);
    const startTime = new anchor.BN(now + 5);    // mulai 5 detik dari sekarang
    const endTime = new anchor.BN(now + 10);      // selesai 10 detik dari sekarang

    await program.methods
      .initializeVesting(totalAmount, startTime, endTime)
      .accounts({
        vestingAccount: vestingPDA,
        vault: vaultPDA,
        admin: admin.publicKey,
        beneficiary: beneficiary.publicKey,
        mint: mintKeypair.publicKey,
        adminTokenAccount: adminTokenAccount,
        tokenProgram: anchor.utils.token.TOKEN_PROGRAM_ID,
        associatedTokenProgram: anchor.utils.token.ASSOCIATED_PROGRAM_ID,
        systemProgram: anchor.web3.SystemProgram.programId,
      })
      .rpc();

    const vesting = await program.account.vestingAccount.fetch(vestingPDA);
    assert.equal(vesting.totalAmount.toString(), totalAmount.toString());
    assert.equal(vesting.claimedAmount.toString(), "0");
    assert.equal(vesting.revoked, false);
    console.log("✅ Vesting initialized, total:", vesting.totalAmount.toString());
  });

  // Test 2: Claim sebelum start — harus gagal
  it("Fails when claim before start time", async () => {
    const beneficiaryTokenAccount = await getAssociatedTokenAddress(
      mintKeypair.publicKey,
      beneficiary.publicKey
    );

    try {
      await program.methods
        .claim()
        .accounts({
          vestingAccount: vestingPDA,
          vault: vaultPDA,
          beneficiaryTokenAccount: beneficiaryTokenAccount,
          beneficiary: beneficiary.publicKey,
          mint: mintKeypair.publicKey,
          tokenProgram: anchor.utils.token.TOKEN_PROGRAM_ID,
          associatedTokenProgram: anchor.utils.token.ASSOCIATED_PROGRAM_ID,
          systemProgram: anchor.web3.SystemProgram.programId,
        })
        .signers([beneficiary])
        .rpc();
      assert.fail("Harusnya error!");
    } catch (err) {
      assert.include(err.message, "VestingNotStarted");
      console.log("✅ Error caught: VestingNotStarted");
    }
  });

  // Test 3: Claim setelah vesting selesai
  it("Claim after vesting ends", async () => {
    // Tunggu vesting selesai (10 detik)
    console.log("⏳ Waiting 12 seconds for vesting to complete...");
    await new Promise(resolve => setTimeout(resolve, 12000));

    const beneficiaryTokenAccount = await getAssociatedTokenAddress(
      mintKeypair.publicKey,
      beneficiary.publicKey
    );

    await program.methods
      .claim()
      .accounts({
        vestingAccount: vestingPDA,
        vault: vaultPDA,
        beneficiaryTokenAccount: beneficiaryTokenAccount,
        beneficiary: beneficiary.publicKey,
        mint: mintKeypair.publicKey,
        tokenProgram: anchor.utils.token.TOKEN_PROGRAM_ID,
        associatedTokenProgram: anchor.utils.token.ASSOCIATED_PROGRAM_ID,
        systemProgram: anchor.web3.SystemProgram.programId,
      })
      .signers([beneficiary])
      .rpc();

    const balance = await provider.connection.getTokenAccountBalance(
      beneficiaryTokenAccount
    );
    assert.equal(balance.value.uiAmount, 1000);
    console.log("✅ Claimed all tokens:", balance.value.uiAmount);
  });

  // Test 4: Revoke vesting
  it("Revoke vesting", async () => {
    // Buat vesting baru untuk di-revoke
    const beneficiary2 = anchor.web3.Keypair.generate();
    const revokeAmount = new anchor.BN(500 * 10 ** 6);
    const now = Math.floor(Date.now() / 1000);

    const [vestingPDA2] = anchor.web3.PublicKey.findProgramAddressSync(
      [Buffer.from("vesting"), mintKeypair.publicKey.toBuffer(), beneficiary2.publicKey.toBuffer()],
      program.programId
    );

    const [vaultPDA2] = anchor.web3.PublicKey.findProgramAddressSync(
      [Buffer.from("vault"), mintKeypair.publicKey.toBuffer(), beneficiary2.publicKey.toBuffer()],
      program.programId
    );

    // Initialize vesting baru
    await program.methods
      .initializeVesting(
        revokeAmount,
        new anchor.BN(now + 60),   // start 60 detik lagi
        new anchor.BN(now + 3600)  // end 1 jam lagi
      )
      .accounts({
        vestingAccount: vestingPDA2,
        vault: vaultPDA2,
        admin: admin.publicKey,
        beneficiary: beneficiary2.publicKey,
        mint: mintKeypair.publicKey,
        adminTokenAccount: adminTokenAccount,
        tokenProgram: anchor.utils.token.TOKEN_PROGRAM_ID,
        associatedTokenProgram: anchor.utils.token.ASSOCIATED_PROGRAM_ID,
        systemProgram: anchor.web3.SystemProgram.programId,
      })
      .rpc();

    const adminBalanceBefore = await provider.connection.getTokenAccountBalance(
      adminTokenAccount
    );

    // Revoke
    await program.methods
      .revoke()
      .accounts({
        vestingAccount: vestingPDA2,
        vault: vaultPDA2,
        admin: admin.publicKey,
        adminTokenAccount: adminTokenAccount,
        mint: mintKeypair.publicKey,
        tokenProgram: anchor.utils.token.TOKEN_PROGRAM_ID,
        associatedTokenProgram: anchor.utils.token.ASSOCIATED_PROGRAM_ID,
        systemProgram: anchor.web3.SystemProgram.programId,
      })
      .rpc();

    const vesting2 = await program.account.vestingAccount.fetch(vestingPDA2);
    assert.equal(vesting2.revoked, true);

    const adminBalanceAfter = await provider.connection.getTokenAccountBalance(
      adminTokenAccount
    );

    assert.isTrue(
      Number(adminBalanceAfter.value.amount) > Number(adminBalanceBefore.value.amount)
    );
    console.log("✅ Vesting revoked, tokens returned to admin");
  });
});