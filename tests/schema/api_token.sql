CREATE TABLE IF NOT EXISTS `ApiToken` (
  `ID`          int(11)      NOT NULL AUTO_INCREMENT,
  `UserID`      int(11)      NOT NULL,
  `Name`        varchar(50)  CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci NOT NULL,
  `TokenPrefix` varchar(16)  NOT NULL,
  `TokenHash`   varchar(64)  NOT NULL,
  `Scopes`      varchar(200) NOT NULL,
  `SpaceIDs`    varchar(200) NULL,
  `CreateAt`    datetime     NOT NULL,
  `ExpiresAt`   datetime     NULL,
  `LastUsedAt`  datetime     NULL,
  `RevokedAt`   datetime     NULL,
  PRIMARY KEY (`ID`),
  UNIQUE KEY `ux_apitoken_hash` (`TokenHash`),
  KEY `ix_apitoken_user` (`UserID`),
  CONSTRAINT `fk_apitoken_user` FOREIGN KEY (`UserID`) REFERENCES `UserCache` (`ID`) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;
