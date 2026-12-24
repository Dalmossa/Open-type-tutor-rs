-- 0001_schema.sql — schema final da referência (OpenTypeTutor-py), consolidado
-- das 17 migrações TypeORM (1700000000000…1700000000016). Fonte da verdade:
-- dump do banco vivo (`data/opentype.sqlite` da referência, 2026-12-24) — as
-- colunas adicionadas por migrações posteriores (role, timezone,
-- pedagogicalPhase/lessonInPhase, completedLessonsSinceMacroBreak/
-- macroBreakEndsAt) já estão incorporadas.
--
-- Idempotente (IF NOT EXISTS): reexecução é no-op, e abrir um banco existente
-- da referência não o altera (ADR-027 + DECISIONS-PENDENTES D1 — importação do
-- banco real preservada). A tabela `migrations` do TypeORM e `sqlite_sequence`
-- não são reproduzidas: o bookkeeping de migrações é do ORM de origem.

CREATE TABLE IF NOT EXISTS "users" (
    "id" text PRIMARY KEY NOT NULL,
    "name" text NOT NULL,
    "email" text NOT NULL,
    "passwordHash" text NOT NULL,
    "createdAt" text NOT NULL,
    "role" text NOT NULL DEFAULT 'user',
    CONSTRAINT "UQ_users_email" UNIQUE ("email")
);

CREATE TABLE IF NOT EXISTS "user_profiles" (
    "userId" text PRIMARY KEY NOT NULL,
    "activeLayout" text NOT NULL,
    "currentLevel" integer NOT NULL,
    "timezone" text NOT NULL DEFAULT 'America/Sao_Paulo'
);

CREATE TABLE IF NOT EXISTS "lessons" (
    "id" text PRIMARY KEY NOT NULL,
    "level" integer NOT NULL,
    "title" text NOT NULL,
    "content" text NOT NULL,
    "targetKeys" text NOT NULL,
    "difficulty" text NOT NULL,
    "type" text NOT NULL,
    "layout" text NOT NULL,
    "pedagogicalPhase" text,
    "lessonInPhase" integer
);

CREATE TABLE IF NOT EXISTS "typing_sessions" (
    "id" text PRIMARY KEY NOT NULL,
    "userId" text NOT NULL,
    "lessonId" text NOT NULL,
    "layout" text NOT NULL,
    "state" text NOT NULL,
    "startedAt" text,
    "completedAt" text,
    "activeDurationMs" integer NOT NULL,
    "metrics" text,
    "keystrokes" text NOT NULL,
    "pausedAt" text,
    "totalPausedDurationMs" integer NOT NULL
);

CREATE INDEX IF NOT EXISTS "IDX_typing_sessions_userId" ON "typing_sessions" ("userId");

CREATE TABLE IF NOT EXISTS "key_performances" (
    "id" text PRIMARY KEY NOT NULL,
    "userId" text NOT NULL,
    "logicalKey" text NOT NULL,
    "layout" text NOT NULL,
    "attempts" integer NOT NULL,
    "errors" integer NOT NULL,
    "averageLatencyMs" integer NOT NULL,
    "lastPracticedAt" text,
    "consecutiveMasterySessions" integer NOT NULL,
    "regressionSessions" integer NOT NULL,
    "masteryState" text NOT NULL,
    CONSTRAINT "UQ_key_performances_user_logicalKey_layout" UNIQUE ("userId", "logicalKey", "layout")
);

CREATE TABLE IF NOT EXISTS "progress" (
    "id" text PRIMARY KEY NOT NULL,
    "userId" text NOT NULL,
    "currentLessonId" text NOT NULL,
    "currentLevel" integer NOT NULL,
    "completedLessons" integer NOT NULL,
    "lastCompletedAt" text,
    CONSTRAINT "UQ_progress_userId" UNIQUE ("userId")
);

CREATE TABLE IF NOT EXISTS "progress_cards" (
    "id" text PRIMARY KEY NOT NULL,
    "userId" text NOT NULL,
    "date" text NOT NULL,
    "phase" text NOT NULL,
    "lessonNumber" integer NOT NULL,
    "insecureKeys" text NOT NULL,
    "discomfortReported" boolean NOT NULL,
    "discomfortDetail" text,
    "nextSessionNote" text NOT NULL,
    "previousBackspaceCount" integer NOT NULL,
    "currentBackspaceCount" integer NOT NULL
);

CREATE INDEX IF NOT EXISTS "IDX_progress_cards_userId" ON "progress_cards" ("userId");

CREATE TABLE IF NOT EXISTS "practice_pacing" (
    "userId" text PRIMARY KEY NOT NULL,
    "accumulatedActiveMs" integer NOT NULL,
    "lastSessionEndedAt" text,
    "completedLessonsSinceMacroBreak" integer NOT NULL DEFAULT 0,
    "macroBreakEndsAt" text
);

CREATE TABLE IF NOT EXISTS "daily_metrics_aggregate" (
    "userId" text NOT NULL,
    "layout" text NOT NULL,
    "date" text NOT NULL,
    "sessionsCompleted" integer NOT NULL DEFAULT 0,
    "totalActiveMs" integer NOT NULL DEFAULT 0,
    "totalGrossChars" integer NOT NULL DEFAULT 0,
    "totalCorrectChars" integer NOT NULL DEFAULT 0,
    "totalErrors" integer NOT NULL DEFAULT 0,
    "totalLatencyMs" integer NOT NULL DEFAULT 0,
    "totalLatencySamples" integer NOT NULL DEFAULT 0,
    "keysPracticed" text NOT NULL DEFAULT '[]',
    "keyCounts" text NOT NULL DEFAULT '{}',
    PRIMARY KEY ("userId", "layout", "date")
);

CREATE TABLE IF NOT EXISTS "key_mastery_transition" (
    "id" integer PRIMARY KEY AUTOINCREMENT NOT NULL,
    "userId" text NOT NULL,
    "logicalKey" text NOT NULL,
    "layout" text NOT NULL,
    "date" text NOT NULL,
    "from" text NOT NULL,
    "to" text NOT NULL
);

CREATE INDEX IF NOT EXISTS "IDX_kmx_user_date" ON "key_mastery_transition" ("userId", "date");

CREATE TABLE IF NOT EXISTS "admin_settings" (
    "id" integer PRIMARY KEY AUTOINCREMENT NOT NULL,
    "macroBreakEnabled" integer NOT NULL DEFAULT 1,
    "macroLessonsThreshold" integer NOT NULL DEFAULT 3,
    "macroBreakDurationMs" integer NOT NULL DEFAULT 10800000,
    "microBlockDurationMs" integer NOT NULL DEFAULT 900000,
    "microBreakDurationMs" integer NOT NULL DEFAULT 180000,
    "updatedAt" text NOT NULL
);

CREATE TABLE IF NOT EXISTS "password_reset_tokens" (
    "id" text PRIMARY KEY NOT NULL,
    "userId" text NOT NULL,
    "tokenHash" text NOT NULL,
    "expiresAt" text NOT NULL,
    "usedAt" text,
    "createdAt" text NOT NULL
);

CREATE INDEX IF NOT EXISTS "IDX_password_reset_tokens_userId" ON "password_reset_tokens" ("userId");

CREATE INDEX IF NOT EXISTS "IDX_password_reset_tokens_expiresAt" ON "password_reset_tokens" ("expiresAt");
