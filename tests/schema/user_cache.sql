-- 測試用的 UserCache 資料表，欄位與定序和正式資料庫一致（Account 與 Password 已放寬長度）。
-- 只給本機用完即丟的測試資料庫使用，會先刪除同名資料表。
DROP TABLE IF EXISTS `UserCache`;
CREATE TABLE `UserCache` (
  `ID` int(11) NOT NULL AUTO_INCREMENT,
  `Account` varchar(254) CHARACTER SET latin1 COLLATE latin1_swedish_ci NOT NULL,
  `Password` varchar(255) CHARACTER SET latin1 COLLATE latin1_swedish_ci NOT NULL,
  `NameZh` varchar(50) CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci DEFAULT NULL,
  `NameEn` varchar(50) CHARACTER SET latin1 COLLATE latin1_swedish_ci DEFAULT NULL,
  `NameOther` varchar(50) CHARACTER SET latin1 COLLATE latin1_swedish_ci DEFAULT NULL,
  `IsActive` tinyint(1) NOT NULL,
  `Manage` varchar(10) CHARACTER SET latin1 COLLATE latin1_swedish_ci NOT NULL,
  PRIMARY KEY (`ID`),
  UNIQUE KEY `Account` (`Account`)
) ENGINE=InnoDB DEFAULT CHARSET=latin1 COLLATE=latin1_swedish_ci;
