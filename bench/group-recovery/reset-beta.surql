-- Maintenance only. Stop old writers first. No automatic startup reset.
-- Refuse an unbound target, changed count or a community outside the scope.
BEGIN TRANSACTION;
IF $confirmation != 'reset-prelaunch-groups'
   OR $expected_namespace = NONE OR $expected_database = NONE
   OR session::ns() != $expected_namespace OR session::db() != $expected_database
   OR $expected_groups = NONE OR $expected_groups <= 0
   OR count(SELECT id FROM grp) != $expected_groups
   OR count(SELECT id FROM cmty LIMIT 1) > 0
   OR count(SELECT id FROM cmty_grp LIMIT 1) > 0
   { THROW 'songbird:reset-refused' };
UPDATE gavatar SET replaced_at=time::now() WHERE replaced_at=NONE RETURN NONE;
DELETE grp_req RETURN NONE;
DELETE grp_link RETURN NONE;
DELETE grp_log RETURN NONE;
DELETE grp_prune RETURN NONE;
DELETE grp_fanout RETURN NONE;
DELETE grp RETURN NONE;
COMMIT TRANSACTION;
