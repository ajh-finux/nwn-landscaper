// SPDX-FileCopyrightText: Copyright (C) 2026 Finux contributors
// SPDX-License-Identifier: GPL-3.0-or-later
import * as z from 'zod/v4';

// Same metre radius for terrain_stroke, edit_map brush and scatter.
export const brushRadius = z.number().min(.625).max(50);
