// SPDX-FileCopyrightText: Copyright (C) 2026 Finux contributors
// SPDX-License-Identifier: GPL-3.0-or-later
import assert from 'node:assert/strict';
import test from 'node:test';
import { brushRadius } from './brush-schema.mjs';

test('brush schema accepts 50 m and rejects greater or invalid radii', () => {
    assert.equal(brushRadius.parse(50), 50);
    assert.equal(brushRadius.safeParse(50.5).success, false);
    assert.equal(brushRadius.safeParse(Infinity).success, false);
    assert.equal(brushRadius.safeParse(.5).success, false);
});
