-- ADR-034: persistência de refresh tokens e revogação em SQLite (RN16, RNF08).
-- Extensão própria do rewrite — 0001_schema.sql permanece idêntico ao dump da
-- referência (ADR-027), preservando a importação do banco vivo sem transformação.

CREATE TABLE IF NOT EXISTS "refresh_tokens" (
    "id" text PRIMARY KEY NOT NULL,
    "userId" text NOT NULL,
    "jti" text NOT NULL,
    "expiresAt" text NOT NULL,
    "revoked" integer NOT NULL DEFAULT 0,
    "createdAt" text NOT NULL,
    CONSTRAINT "UQ_refresh_tokens_user_jti" UNIQUE ("userId", "jti")
);

CREATE INDEX IF NOT EXISTS "IDX_refresh_tokens_userId" ON "refresh_tokens" ("userId");

CREATE INDEX IF NOT EXISTS "IDX_refresh_tokens_revoked" ON "refresh_tokens" ("revoked");
