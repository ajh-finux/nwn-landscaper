// SPDX-FileCopyrightText: Copyright (C) 2026 plenarius
// SPDX-License-Identifier: GPL-3.0-or-later
// Stills for the blend-ground prototype: each shot jumps the invisible PC, snaps the camera, then logs "ETSHOT name@seconds".
void main();
void Say(string s) { PrintString("ETSHOT " + s); }
object AreaOf(string r)
{
    object a = GetFirstArea();
    while (GetIsObjectValid(a)) { if (GetResRef(a) == r) return a; a = GetNextArea(); }
    return OBJECT_INVALID;
}
void main()
{
    object pc = GetFirstPC();
    object mod = GetModule();
    if (!GetIsObjectValid(pc) || !GetIsObjectValid(GetArea(pc))) { DelayCommand(1.0, ExecuteScript("ls_tour", mod)); return; }
    int step = GetLocalInt(mod, "step");
    SetLocalInt(mod, "step", step + 1);
    int shot = step / 2;
    string area = "", name = "";
    float x = 0.0, y = 0.0, face = 0.0, dist = 4.0, pitch = 86.0;
    // lsplains: the trail; play camera (dist 10, pitch 55), close up, looking down on a tile border, from high.
    if (shot == 0) { area = "lsplains"; name = "plains_play_a"; x = 75.0; y = 72.0; face = 90.0; dist = 10.0; pitch = 55.0; }
    else if (shot == 1) { area = "lsplains"; name = "plains_close_a"; x = 75.0; y = 72.0; face = 90.0; dist = 2.5; pitch = 70.0; }
    else if (shot == 2) { area = "lsplains"; name = "plains_down_a"; x = 70.0; y = 70.0; face = 90.0; dist = 3.0; pitch = 20.0; }
    else if (shot == 3) { area = "lsplains"; name = "plains_play_b"; x = 85.0; y = 122.0; face = 45.0; dist = 10.0; pitch = 55.0; }
    else if (shot == 4) { area = "lsplains"; name = "plains_close_b"; x = 85.0; y = 122.0; face = 45.0; dist = 2.5; pitch = 70.0; }
    else if (shot == 5) { area = "lsplains"; name = "plains_high"; x = 60.0; y = 60.0; face = 45.0; dist = 25.0; pitch = 30.0; }
    // lscanyon: the canyon floor where sand, gravel, earth and grass meet.
    else if (shot == 6) { area = "lscanyon"; name = "canyon_play_a"; x = 125.0; y = 45.0; face = 90.0; dist = 10.0; pitch = 55.0; }
    else if (shot == 7) { area = "lscanyon"; name = "canyon_close_a"; x = 125.0; y = 45.0; face = 90.0; dist = 2.5; pitch = 70.0; }
    else if (shot == 8) { area = "lscanyon"; name = "canyon_down_a"; x = 120.0; y = 40.0; face = 90.0; dist = 3.0; pitch = 20.0; }
    else if (shot == 9) { area = "lscanyon"; name = "canyon_play_b"; x = 85.0; y = 65.0; face = 0.0; dist = 10.0; pitch = 55.0; }
    else if (shot == 10) { area = "lscanyon"; name = "canyon_high"; x = 80.0; y = 55.0; face = 90.0; dist = 25.0; pitch = 30.0; }
    // The edge scenery past the west edge: from just inside, looking out.
    else if (shot == 11) { area = "lsplains"; name = "plains_edge"; x = 6.0; y = 90.0; face = 180.0; dist = 8.0; pitch = 72.0; }
    else if (shot == 12) { area = "lscanyon"; name = "canyon_edge"; x = 6.0; y = 55.0; face = 180.0; dist = 8.0; pitch = 72.0; }
    else if (shot == 13) { area = "lsplains"; name = "plains_edge_near"; x = 4.0; y = 70.0; face = 200.0; dist = 3.0; pitch = 60.0; }
    else { Say("done"); return; }
    object a = AreaOf(area);
    if (!GetIsObjectValid(a)) { SetLocalInt(mod, "step", step + 2); ExecuteScript("ls_tour", mod); return; }
    if (step % 2 == 0)
    {
        if (!GetLocalInt(mod, "hidden"))
        {
            SetLocalInt(mod, "hidden", 1);
            ApplyEffectToObject(DURATION_TYPE_PERMANENT, SupernaturalEffect(EffectVisualEffect(VFX_DUR_CUTSCENE_INVISIBILITY)), pc);
            SetCutsceneMode(pc, TRUE, FALSE);
        }
        SetTime(13, 0, 0, 0);
        SetWeather(a, WEATHER_CLEAR);
        AssignCommand(pc, ClearAllActions());
        LockCameraDirection(pc, FALSE);
        LockCameraPitch(pc, FALSE);
        LockCameraDistance(pc, FALSE);
        AssignCommand(pc, JumpToLocation(Location(a, Vector(x, y, 0.0), face)));
        AssignCommand(pc, ActionDoCommand(SetFacing(face)));
        DelayCommand(GetArea(pc) == a ? 6.0 : 40.0, ExecuteScript("ls_tour", mod));
        return;
    }
    SetCameraLimits(pc, 1.0, 89.0, 1.0, 30.0);
    AssignCommand(pc, SetCameraFacing(face, dist, pitch, CAMERA_TRANSITION_TYPE_SNAP));
    DelayCommand(1.5, LockCameraDirection(pc, TRUE));
    DelayCommand(1.5, LockCameraPitch(pc, TRUE));
    DelayCommand(1.5, LockCameraDistance(pc, TRUE));
    Say(name + "@8");
    DelayCommand(14.0, ExecuteScript("ls_tour", mod));
}
